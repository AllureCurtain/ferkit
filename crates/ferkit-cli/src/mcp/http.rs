use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use ferkit_core::ToolRegistry;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::handlers::handle_tool_call;
use super::sandbox::PathSandbox;
use super::session::{remove_in_flight, IncomingAction, McpSession};
use super::{McpServerConfig, MAX_MCP_PAYLOAD_BYTES};

/// Maximum HTTP header block size (64 KiB) for Streamable HTTP transport.
const MAX_HTTP_HEADER_BYTES: usize = 64 * 1024;
/// Maximum HTTP request body size (12 MiB) for Streamable HTTP transport.
const MAX_HTTP_BODY_BYTES: usize = MAX_MCP_PAYLOAD_BYTES * 2;

static HTTP_SESSION_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Validates that an HTTP bind address refers strictly to a loopback interface
/// (`127.0.0.0/8`, `::1`, or `localhost`).
pub fn validate_loopback_bind(addr: &str) -> Result<()> {
    let trimmed = addr.trim();
    let host = if let Some(rest) = trimmed.strip_prefix('[') {
        let Some((ipv6, _)) = rest.split_once(']') else {
            anyhow::bail!("Invalid HTTP bind address `{addr}`: missing closing `]`");
        };
        ipv6
    } else if let Some((h, _port)) = trimmed.rsplit_once(':') {
        h
    } else {
        anyhow::bail!("Invalid HTTP bind address `{addr}`: expected `<host>:<port>`");
    };

    if host.eq_ignore_ascii_case("localhost") {
        return Ok(());
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        if ip.is_loopback() {
            return Ok(());
        }
    }
    anyhow::bail!(
        "Refusing to bind MCP Streamable HTTP server to non-loopback address `{addr}` (use 127.0.0.1, [::1], or localhost)"
    );
}

/// Validates an HTTP `Origin` header to prevent DNS rebinding against local MCP HTTP servers.
pub fn is_allowed_origin(origin: &str) -> bool {
    let trimmed = origin.trim();
    let Some(rest) = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("HTTP://"))
    else {
        return false;
    };

    for prefix in ["localhost", "127.0.0.1", "[::1]"] {
        if rest.len() >= prefix.len() && rest[..prefix.len()].eq_ignore_ascii_case(prefix) {
            let suffix = &rest[prefix.len()..];
            if suffix.is_empty() {
                return true;
            }
            if let Some(port) = suffix.strip_prefix(':') {
                return !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
            }
        }
    }
    false
}

fn generate_http_session_id() -> String {
    let seq = HTTP_SESSION_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0u128, |d| d.as_nanos());
    let pid = std::process::id();
    let mut hasher = Sha256::new();
    hasher.update(seq.to_le_bytes());
    hasher.update(nanos.to_le_bytes());
    hasher.update(pid.to_le_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(32);
    for b in &digest[..16] {
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

pub(super) fn run_http_server(registry: &ToolRegistry, config: McpServerConfig) -> Result<()> {
    let bind_addr = config
        .http_bind
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("http_bind address is missing"))?;
    validate_loopback_bind(bind_addr)?;
    let listener = TcpListener::bind(bind_addr)
        .with_context(|| format!("Failed to bind MCP Streamable HTTP listener on `{bind_addr}`"))?;
    let local_addr = listener.local_addr()?;
    tracing::info!(addr = %local_addr, "MCP Streamable HTTP server listening on /mcp");
    serve_http_listener(registry, config, listener, None)
}

/// Serves MCP Streamable HTTP requests on an already-bound `TcpListener`.
/// Passing `Some(shutdown)` allows integration tests to stop the server cleanly.
pub fn serve_http_listener(
    registry: &ToolRegistry,
    config: McpServerConfig,
    listener: TcpListener,
    shutdown: Option<Arc<AtomicBool>>,
) -> Result<()> {
    let sandbox = PathSandbox::from_dirs(&config.allow_dirs, &config.allow_write_dirs)?;
    let jobs = config.jobs.clamp(1, 8);
    let sessions: Arc<Mutex<HashMap<String, McpSession>>> = Arc::new(Mutex::new(HashMap::new()));

    let (tx, rx) = mpsc::sync_channel::<TcpStream>(usize::from(jobs) * 4);
    let receiver = Mutex::new(rx);
    let rx = &receiver;
    let config_ref = &config;
    let sandbox_ref = &sandbox;

    std::thread::scope(move |scope| -> Result<()> {
        let mut workers = Vec::with_capacity(usize::from(jobs));
        for _ in 0..jobs {
            let sessions = Arc::clone(&sessions);
            workers.push(scope.spawn(move || loop {
                let stream = rx.lock().unwrap_or_else(|e| e.into_inner()).recv();
                let Ok(stream) = stream else { break };
                let _ =
                    handle_http_connection(stream, registry, config_ref, sandbox_ref, &sessions);
            }));
        }

        for incoming in listener.incoming() {
            if shutdown
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::SeqCst))
            {
                break;
            }
            match incoming {
                Ok(stream) => {
                    if shutdown
                        .as_ref()
                        .is_some_and(|flag| flag.load(Ordering::SeqCst))
                    {
                        break;
                    }
                    if tx.try_send(stream).is_err() {
                        tracing::warn!("MCP HTTP worker queue saturated; dropping connection");
                    }
                }
                Err(err) => {
                    if shutdown
                        .as_ref()
                        .is_some_and(|flag| flag.load(Ordering::SeqCst))
                    {
                        break;
                    }
                    tracing::warn!(?err, "MCP HTTP accept error");
                }
            }
        }

        drop(tx);
        for worker in workers {
            let _ = worker.join();
        }
        Ok(())
    })
}

/// Helper for tests and callers to bind a loopback `TcpListener` (supports `127.0.0.1:0`).
#[allow(dead_code)]
pub fn bind_http_listener(addr: &str) -> Result<(TcpListener, SocketAddr)> {
    validate_loopback_bind(addr)?;
    let listener = TcpListener::bind(addr)
        .with_context(|| format!("Failed to bind MCP Streamable HTTP listener on `{addr}`"))?;
    let local = listener.local_addr()?;
    Ok((listener, local))
}

struct ParsedHttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn read_http_request(stream: &TcpStream) -> Result<Option<ParsedHttpRequest>, (u16, &'static str)> {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    let n = reader
        .read_line(&mut request_line)
        .map_err(|_| (400, "Bad Request"))?;
    if n == 0 {
        return Ok(None);
    }
    let mut total_header_bytes = n;
    let parts: Vec<&str> = request_line
        .trim_end_matches(['\r', '\n'])
        .split_whitespace()
        .collect();
    if parts.len() < 2 {
        return Err((400, "Bad Request"));
    }
    let method = parts[0].to_ascii_uppercase();
    let path = parts[1].split('?').next().unwrap_or(parts[1]).to_owned();

    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        let read = reader
            .read_line(&mut line)
            .map_err(|_| (400, "Bad Request"))?;
        if read == 0 {
            break;
        }
        total_header_bytes = total_header_bytes.saturating_add(read);
        if total_header_bytes > MAX_HTTP_HEADER_BYTES {
            return Err((431, "Request Header Fields Too Large"));
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, val)) = trimmed.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), val.trim().to_owned());
        }
    }

    let content_length = match headers.get("content-length") {
        None => 0usize,
        Some(raw) => raw.parse::<usize>().map_err(|_| (400, "Bad Request"))?,
    };
    if content_length > MAX_HTTP_BODY_BYTES {
        return Err((413, "Payload Too Large"));
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader
            .read_exact(&mut body)
            .map_err(|_| (400, "Bad Request"))?;
    }

    Ok(Some(ParsedHttpRequest {
        method,
        path,
        headers,
        body,
    }))
}

fn write_http_response(
    stream: &mut TcpStream,
    status_code: u16,
    reason: &str,
    extra_headers: &[(&str, &str)],
    body: &[u8],
) -> io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {status_code} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        let _ = write!(&mut head, "{k}: {v}\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    if !body.is_empty() {
        stream.write_all(body)?;
    }
    stream.flush()
}

fn handle_http_connection(
    mut stream: TcpStream,
    registry: &ToolRegistry,
    config: &McpServerConfig,
    sandbox: &PathSandbox,
    sessions: &Arc<Mutex<HashMap<String, McpSession>>>,
) -> io::Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

    let req = match read_http_request(&stream) {
        Ok(Some(req)) => req,
        Ok(None) => return Ok(()),
        Err((code, reason)) => {
            let body = json!({ "error": reason }).to_string();
            return write_http_response(
                &mut stream,
                code,
                reason,
                &[("Content-Type", "application/json")],
                body.as_bytes(),
            );
        }
    };

    if let Some(origin) = req.headers.get("origin") {
        if !is_allowed_origin(origin) {
            let body = json!({ "error": "Forbidden: disallowed Origin header" }).to_string();
            return write_http_response(
                &mut stream,
                403,
                "Forbidden",
                &[("Content-Type", "application/json")],
                body.as_bytes(),
            );
        }
    }

    if req.path != "/mcp" {
        let body = json!({ "error": "Not Found" }).to_string();
        return write_http_response(
            &mut stream,
            404,
            "Not Found",
            &[("Content-Type", "application/json")],
            body.as_bytes(),
        );
    }

    match req.method.as_str() {
        "GET" => write_http_response(
            &mut stream,
            405,
            "Method Not Allowed",
            &[("Allow", "POST, DELETE")],
            b"",
        ),
        "DELETE" => {
            if let Some(sid) = req.headers.get("mcp-session-id") {
                if let Ok(mut guard) = sessions.lock() {
                    guard.remove(sid);
                }
            }
            write_http_response(&mut stream, 204, "No Content", &[], b"")
        }
        "POST" => {
            let rpc_req: Value = match serde_json::from_slice(&req.body) {
                Ok(v) => v,
                Err(err) => {
                    let resp = json!({
                        "jsonrpc": "2.0",
                        "id": Value::Null,
                        "error": {
                            "code": -32700,
                            "message": format!("Parse error: {err}")
                        }
                    });
                    let body = serde_json::to_vec(&resp).unwrap_or_default();
                    return write_http_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &[("Content-Type", "application/json")],
                        &body,
                    );
                }
            };

            let is_initialize = rpc_req.get("method").and_then(Value::as_str) == Some("initialize");
            let incoming_sid = req.headers.get("mcp-session-id").cloned();

            let (session_id_out, action, in_flight_ref) = if is_initialize {
                let mut session = McpSession::from_server_config(config, sandbox.clone());
                let action = session.classify_message(&rpc_req, registry);
                let in_flight = Arc::clone(&session.in_flight);
                let new_sid = generate_http_session_id();
                if let Ok(mut guard) = sessions.lock() {
                    if guard.len() >= 256 {
                        if let Some(evict_key) = guard.keys().next().cloned() {
                            guard.remove(&evict_key);
                        }
                    }
                    guard.insert(new_sid.clone(), session);
                }
                (Some(new_sid), action, in_flight)
            } else if let Some(sid) = incoming_sid {
                let mut guard = sessions.lock().unwrap_or_else(|e| e.into_inner());
                let Some(session) = guard.get_mut(&sid) else {
                    let body = json!({ "error": "Unknown or expired Mcp-Session-Id" }).to_string();
                    return write_http_response(
                        &mut stream,
                        404,
                        "Not Found",
                        &[("Content-Type", "application/json")],
                        body.as_bytes(),
                    );
                };
                let action = session.classify_message(&rpc_req, registry);
                let in_flight = Arc::clone(&session.in_flight);
                (Some(sid), action, in_flight)
            } else {
                let mut session = McpSession::from_server_config(config, sandbox.clone());
                let action = session.classify_message(&rpc_req, registry);
                let in_flight = Arc::clone(&session.in_flight);
                (None, action, in_flight)
            };

            let response_opt = match action {
                IncomingAction::None => None,
                IncomingAction::Respond(resp) => Some(resp),
                IncomingAction::ExecuteToolCall {
                    req_id,
                    req_key,
                    req_seq,
                    params,
                    ctx,
                    cancel,
                } => {
                    let resp = handle_tool_call(req_id, &params, registry, &ctx, &cancel, None);
                    remove_in_flight(&in_flight_ref, &req_key, req_seq);
                    Some(resp)
                }
            };

            match response_opt {
                None => {
                    let mut hdrs: Vec<(&str, &str)> = Vec::new();
                    if let Some(sid) = session_id_out.as_deref() {
                        hdrs.push(("Mcp-Session-Id", sid));
                    }
                    write_http_response(&mut stream, 202, "Accepted", &hdrs, b"")
                }
                Some(resp) => {
                    let body = serde_json::to_vec(&resp).unwrap_or_default();
                    let mut hdrs: Vec<(&str, &str)> = vec![("Content-Type", "application/json")];
                    if let Some(sid) = session_id_out.as_deref() {
                        hdrs.push(("Mcp-Session-Id", sid));
                    }
                    write_http_response(&mut stream, 200, "OK", &hdrs, &body)
                }
            }
        }
        _ => write_http_response(
            &mut stream,
            405,
            "Method Not Allowed",
            &[("Allow", "POST, DELETE")],
            b"",
        ),
    }
}
