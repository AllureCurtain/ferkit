//! Zero-overhead Model Context Protocol (MCP) JSON-RPC 2.0 server over `stdio`.
//!
//! Exposes every atomic tool registered in `ferkit-core` (plus `ferkit_pipeline` and `ferkit_detect`)
//! to AI Coding Agents (Claude Code, Cursor, Codex, Windsurf, etc.) via `ferkit mcp`.

use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Instant;

use anyhow::Result;
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use ferkit_core::{
    CancellationToken, Pipeline, SmartDetector, ToolCategory, ToolInput, ToolOptions, ToolOutput,
    ToolRegistry,
};
use serde_json::{json, Map, Value};

/// MCP protocol revisions supported by this server (newest first).
const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";

/// Immutable per-call execution context passed to the background MCP worker thread.
#[derive(Debug, Clone)]
struct CallContext {
    emit_structured: bool,
    allowed_categories: Option<Vec<ToolCategory>>,
}

impl CallContext {
    fn category_allowed(&self, cat: ToolCategory) -> bool {
        self.allowed_categories
            .as_ref()
            .is_none_or(|allowed| allowed.contains(&cat))
    }
}

/// Action produced when parsing a single JSON-RPC 2.0 message on the reader thread.
enum IncomingAction {
    /// Notification or ignored frame (no response emitted).
    None,
    /// Immediate lightweight response (`initialize`, `ping`, `tools/list`, or validation error).
    Respond(Value),
    /// Potentially long-running `tools/call` executed on the worker thread while the reader
    /// thread stays responsive to `notifications/cancelled`.
    ExecuteToolCall {
        req_id: Value,
        req_key: String,
        params: Value,
        ctx: CallContext,
        cancel: CancellationToken,
    },
}

/// Stateful MCP stdio session tracking initialization state, negotiated protocol version,
/// category allowlist, and shared in-flight cancellation tokens.
#[derive(Debug, Default)]
pub struct McpSession {
    initialized: bool,
    negotiated_version: Option<&'static str>,
    allowed_categories: Option<Vec<ToolCategory>>,
    in_flight: Arc<Mutex<HashMap<String, CancellationToken>>>,
}

impl McpSession {
    /// Creates a new MCP session exposing all registered tools.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a new MCP session scoped to specific tool categories (still keeping `ferkit_pipeline` & `ferkit_detect`).
    pub fn with_categories(categories: Option<Vec<ToolCategory>>) -> Self {
        Self {
            initialized: false,
            negotiated_version: None,
            allowed_categories: categories,
            in_flight: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn supports_annotations(&self) -> bool {
        matches!(
            self.negotiated_version.unwrap_or(DEFAULT_PROTOCOL_VERSION),
            "2025-03-26" | "2025-06-18"
        )
    }

    fn supports_structured_content(&self) -> bool {
        self.negotiated_version.unwrap_or(DEFAULT_PROTOCOL_VERSION) == "2025-06-18"
    }

    /// Classifies and validates an incoming JSON-RPC 2.0 message on the reader thread.
    /// `notifications/cancelled` triggers immediate cancellation of the matching in-flight token.
    fn classify_message(&mut self, req: &Value, registry: &ToolRegistry) -> IncomingAction {
        let Some(obj) = req.as_object() else {
            return IncomingAction::Respond(rpc_err(
                Value::Null,
                -32600,
                "Invalid Request: JSON-RPC message must be a JSON object",
            ));
        };

        let id_opt = obj.get("id");
        let is_notification = id_opt.is_none();

        if let Some(id_val) = id_opt {
            if !matches!(id_val, Value::Null | Value::Number(_) | Value::String(_)) {
                return IncomingAction::Respond(rpc_err(
                    Value::Null,
                    -32600,
                    "Invalid Request: `id` must be a string, number, or null",
                ));
            }
        }
        let req_id = id_opt.cloned().unwrap_or(Value::Null);

        if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return if is_notification {
                IncomingAction::None
            } else {
                IncomingAction::Respond(rpc_err(
                    req_id,
                    -32600,
                    "Invalid Request: `jsonrpc` must be \"2.0\"",
                ))
            };
        }

        let Some(method) = obj.get("method").and_then(Value::as_str) else {
            return if is_notification {
                IncomingAction::None
            } else {
                IncomingAction::Respond(rpc_err(
                    req_id,
                    -32600,
                    "Invalid Request: missing or non-string `method`",
                ))
            };
        };

        // JSON-RPC 2.0 notifications omit `id` and expect no response frame.
        if is_notification {
            if method == "notifications/cancelled" {
                if let Some(req_key) = obj
                    .get("params")
                    .and_then(|p| p.get("requestId"))
                    .map(request_id_key)
                {
                    let removed = self
                        .in_flight
                        .lock()
                        .ok()
                        .and_then(|mut map| map.remove(&req_key));
                    if let Some(token) = removed {
                        token.cancel();
                        tracing::debug!(request_id = %req_key, "cancelled in-flight MCP request");
                    }
                }
            }
            return IncomingAction::None;
        }

        let params = match obj.get("params") {
            None | Some(Value::Null) => json!({}),
            Some(v @ Value::Object(_)) => v.clone(),
            Some(_) => {
                return IncomingAction::Respond(rpc_err(
                    req_id,
                    -32602,
                    "Invalid params: `params` must be a JSON object",
                ));
            }
        };

        let started = Instant::now();
        let action = match method {
            "initialize" => {
                let requested = params.get("protocolVersion").and_then(Value::as_str);
                let negotiated = requested
                    .and_then(|v| {
                        SUPPORTED_PROTOCOL_VERSIONS
                            .iter()
                            .copied()
                            .find(|&s| s == v)
                    })
                    .unwrap_or(DEFAULT_PROTOCOL_VERSION);
                self.negotiated_version = Some(negotiated);
                self.initialized = true;
                tracing::info!(protocol_version = negotiated, "MCP session initialized");

                IncomingAction::Respond(rpc_ok(
                    req_id,
                    json!({
                        "protocolVersion": negotiated,
                        "capabilities": {
                            "tools": {
                                "listChanged": false
                            }
                        },
                        "serverInfo": {
                            "name": "ferkit",
                            "version": env!("CARGO_PKG_VERSION")
                        }
                    }),
                ))
            }
            "ping" => IncomingAction::Respond(rpc_ok(req_id, json!({}))),
            "tools/list" => {
                if !self.initialized {
                    return IncomingAction::Respond(rpc_err(
                        req_id,
                        -32002,
                        "Server not initialized: call `initialize` before `tools/list`",
                    ));
                }
                IncomingAction::Respond(rpc_ok(
                    req_id,
                    json!({
                        "tools": build_mcp_tool_list(
                            registry,
                            self.allowed_categories.as_deref(),
                            self.supports_annotations(),
                            self.supports_structured_content(),
                        )
                    }),
                ))
            }
            "tools/call" => {
                if !self.initialized {
                    return IncomingAction::Respond(rpc_err(
                        req_id,
                        -32002,
                        "Server not initialized: call `initialize` before `tools/call`",
                    ));
                }
                let req_key = request_id_key(&req_id);
                let cancel = CancellationToken::new();
                if let Ok(mut map) = self.in_flight.lock() {
                    map.insert(req_key.clone(), cancel.clone());
                }
                let ctx = CallContext {
                    emit_structured: self.supports_structured_content(),
                    allowed_categories: self.allowed_categories.clone(),
                };
                IncomingAction::ExecuteToolCall {
                    req_id,
                    req_key,
                    params,
                    ctx,
                    cancel,
                }
            }
            _ => IncomingAction::Respond(rpc_err(
                req_id,
                -32601,
                format!("Method not found: `{method}`"),
            )),
        };

        tracing::debug!(
            method = method,
            elapsed_ms = started.elapsed().as_secs_f64() * 1000.0,
            "dispatched MCP request"
        );
        action
    }

    /// Processes a single JSON-RPC 2.0 message synchronously (returns `None` for valid notifications).
    #[allow(dead_code)]
    pub fn handle_message(&mut self, req: &Value, registry: &ToolRegistry) -> Option<Value> {
        match self.classify_message(req, registry) {
            IncomingAction::None => None,
            IncomingAction::Respond(resp) => Some(resp),
            IncomingAction::ExecuteToolCall {
                req_id,
                req_key,
                params,
                ctx,
                cancel,
            } => {
                let resp = handle_tool_call(req_id, &params, registry, &ctx, &cancel);
                if let Ok(mut map) = self.in_flight.lock() {
                    map.remove(&req_key);
                }
                Some(resp)
            }
        }
    }
}

fn request_id_key(id: &Value) -> String {
    match id {
        Value::String(s) => format!("s:{s}"),
        Value::Number(n) => format!("n:{n}"),
        _ => "null".to_owned(),
    }
}

enum WorkerJob {
    Emit(Value),
    ToolCall {
        req_id: Value,
        req_key: String,
        params: Value,
        ctx: CallContext,
        cancel: CancellationToken,
    },
}

/// Runs the line-delimited JSON-RPC 2.0 MCP server loop reading `stdin` and writing `stdout`.
///
/// One worker keeps the historical FIFO order. With --jobs, responses carry their request IDs
/// and may arrive out of order. A saturated pool rejects new calls without blocking cancellation.
pub fn run_stdio_server(
    registry: &ToolRegistry,
    allowed_categories: Option<Vec<ToolCategory>>,
    jobs: u8,
) -> Result<()> {
    let mut session = McpSession::with_categories(allowed_categories);
    let (tx, rx) = mpsc::sync_channel::<WorkerJob>(32);
    let receiver = Mutex::new(rx);
    let rx = &receiver;
    std::thread::scope(move |scope| -> Result<()> {
        let mut workers = Vec::new();
        for _ in 0..jobs {
            let in_flight = Arc::clone(&session.in_flight);
            workers.push(scope.spawn(move || -> Result<()> {
                loop {
                    let job = rx.lock().unwrap_or_else(|e| e.into_inner()).recv();
                    let Ok(job) = job else { break };
                    let resp = match job {
                        WorkerJob::Emit(v) => v,
                        WorkerJob::ToolCall {
                            req_id,
                            req_key,
                            params,
                            ctx,
                            cancel,
                        } => {
                            let started = Instant::now();
                            let resp = handle_tool_call(req_id, &params, registry, &ctx, &cancel);
                            if let Ok(mut map) = in_flight.lock() {
                                map.remove(&req_key);
                            }
                            tracing::debug!(
                                request_id = %req_key,
                                elapsed_ms = started.elapsed().as_secs_f64() * 1000.0,
                                cancelled = cancel.is_cancelled(),
                                "completed MCP tools/call"
                            );
                            resp
                        }
                    };
                    write_response(&resp)?;
                }
                Ok(())
            }));
        }
        let stdin = io::stdin();
        for line in stdin.lock().lines() {
            let line = line?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }

            let req: Value = match serde_json::from_str(trimmed) {
                Ok(v) => v,
                Err(err) => {
                    tracing::warn!(?err, "failed to parse incoming MCP JSON-RPC frame");
                    let resp = json!({
                        "jsonrpc": "2.0",
                        "id": Value::Null,
                        "error": {
                            "code": -32700,
                            "message": format!("Parse error: {err}"),
                        }
                    });
                    if !queue_job(&tx, WorkerJob::Emit(resp), &session)? {
                        break;
                    }
                    continue;
                }
            };

            match session.classify_message(&req, registry) {
                IncomingAction::None => {}
                IncomingAction::Respond(resp) => {
                    if !queue_job(&tx, WorkerJob::Emit(resp), &session)? {
                        break;
                    }
                }
                IncomingAction::ExecuteToolCall {
                    req_id,
                    req_key,
                    params,
                    ctx,
                    cancel,
                } => {
                    let job = WorkerJob::ToolCall {
                        req_id,
                        req_key,
                        params,
                        ctx,
                        cancel,
                    };
                    if !queue_job(&tx, job, &session)? {
                        break;
                    }
                }
            }
        }

        // Drop sender so the worker drains remaining queued jobs and exits cleanly.
        drop(tx);
        for worker in workers {
            worker
                .join()
                .map_err(|_| anyhow::anyhow!("MCP worker panicked"))??;
        }
        Ok(())
    })
}

fn queue_job(
    tx: &mpsc::SyncSender<WorkerJob>,
    job: WorkerJob,
    session: &McpSession,
) -> Result<bool> {
    match tx.try_send(job) {
        Ok(()) => {}
        Err(mpsc::TrySendError::Disconnected(_)) => return Ok(false),
        Err(mpsc::TrySendError::Full(WorkerJob::Emit(resp))) => write_response(&resp)?,
        Err(mpsc::TrySendError::Full(WorkerJob::ToolCall {
            req_id, req_key, ..
        })) => {
            if let Ok(mut map) = session.in_flight.lock() {
                map.remove(&req_key);
            }
            write_response(&rpc_err(req_id, -32000, "Server busy, retry later"))?;
        }
    }
    Ok(true)
}

fn write_response(response: &Value) -> Result<()> {
    let line = serde_json::to_string(response)?;
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{line}")?;
    stdout.flush()?;
    Ok(())
}

/// Prints ready-to-paste MCP client configuration snippets for popular AI coding clients.
pub fn render_client_config(client: &str, categories: &[ToolCategory]) -> Result<String> {
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.into_os_string().into_string().ok())
        .unwrap_or_else(|| "ferkit".to_owned());

    let mut args: Vec<String> = vec!["mcp".to_owned()];
    if !categories.is_empty() {
        let joined = categories
            .iter()
            .map(ToolCategory::slug)
            .collect::<Vec<_>>()
            .join(",");
        args.push("--categories".to_owned());
        args.push(joined);
    }

    match client {
        "codex" => Ok(format!("[mcp_servers.ferkit]\ncommand = {}\nargs = {}",serde_json::to_string(&exe)?,serde_json::to_string(&args)?)),
        "claude-code" => {
            let quoted_cmd = if exe.contains(' ') {
                format!("\"{exe}\"")
            } else {
                exe
            };
            Ok(format!(
                "claude mcp add ferkit -- {quoted_cmd} {}",
                args.join(" ")
            ))
        }
        "claude-desktop" | "cursor" | "generic" => {
            let doc = json!({
                "mcpServers": {
                    "ferkit": {
                        "command": exe,
                        "args": args
                    }
                }
            });
            Ok(serde_json::to_string_pretty(&doc)?)
        }
        other => anyhow::bail!(
            "unsupported MCP client `{other}` (valid: claude-code, claude-desktop, cursor, codex, generic)"
        ),
    }
}

/// Stateless helper processing a single JSON-RPC 2.0 message (returns `None` for notifications).
#[allow(dead_code)]
pub fn handle_rpc_message(req: &Value, registry: &ToolRegistry) -> Option<Value> {
    let mut session = McpSession::new();
    session.handle_message(req, registry)
}

fn generic_output_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "result": {}
        },
        "required": ["result"]
    })
}

fn build_tool_annotations(idempotent: bool) -> Value {
    json!({
        "readOnlyHint": true,
        "destructiveHint": false,
        "idempotentHint": idempotent,
        "openWorldHint": false
    })
}

fn build_mcp_tool_list(
    registry: &ToolRegistry,
    allowed_categories: Option<&[ToolCategory]>,
    include_annotations: bool,
    include_output_schema: bool,
) -> Vec<Value> {
    let mut tools = Vec::with_capacity(registry.list().len() + 2);

    for tool in registry.list() {
        if let Some(allowed) = allowed_categories {
            if !allowed.contains(&tool.category()) {
                continue;
            }
        }
        let mut props = Map::new();
        if tool.is_two_pane() {
            props.insert(
                "left".to_owned(),
                json!({ "type": "string", "description": "Left / primary text buffer" }),
            );
            props.insert(
                "right".to_owned(),
                json!({ "type": "string", "description": "Right / secondary text buffer" }),
            );
        } else {
            props.insert(
                "input".to_owned(),
                json!({ "type": "string", "description": "Primary UTF-8 input payload" }),
            );
        }

        for spec in tool.options_schema() {
            props.insert(spec.key.to_owned(), spec.to_json_schema());
        }

        let required = if tool.is_two_pane() {
            json!(["left", "right"])
        } else if tool.accepts_empty_input() {
            json!([])
        } else {
            json!(["input"])
        };

        let mcp_name = format!("ferkit_{}", tool.id().replace('-', "_"));
        let mut entry = json!({
            "name": mcp_name,
            "description": format!("[{}] {}", tool.name(), tool.summary()),
            "inputSchema": {
                "type": "object",
                "properties": props,
                "required": required,
                "additionalProperties": false
            }
        });
        if include_annotations {
            entry["annotations"] = build_tool_annotations(tool.is_deterministic());
        }
        if include_output_schema {
            entry["outputSchema"] = generic_output_schema();
        }
        tools.push(entry);
    }

    // Meta-tool 1: Multi-step Recipe Pipeline
    let mut pipeline_entry = json!({
        "name": "ferkit_pipeline",
        "description": "Execute a multi-step deterministic FerKit recipe pipeline (e.g. `url-decode | base64-decode | json-format`)",
        "inputSchema": {
            "type": "object",
            "properties": {
                "recipe": {
                    "type": "string",
                    "description": "Pipe-separated tool chain (e.g. `url-decode | base64-decode | json-query filter='.user'`)"
                },
                "input": {
                    "type": "string",
                    "description": "Initial input payload fed into step 1"
                }
            },
            "required": ["recipe", "input"],
            "additionalProperties": false
        }
    });
    if include_annotations {
        pipeline_entry["annotations"] = build_tool_annotations(false);
    }
    if include_output_schema {
        pipeline_entry["outputSchema"] = generic_output_schema();
    }
    tools.push(pipeline_entry);

    // Meta-tool 2: Heuristic Smart Detection
    let mut detect_entry = json!({
        "name": "ferkit_detect",
        "description": "Run <5ms heuristic Smart Detection on an unknown string to identify JWT, Gzip, X.509 PEM, TOTP, HTTP headers, User-Agent, .env, CIDR, SQL, XML, JSON, YAML, TOML, Cron, Timestamp, Base64, etc.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "input": {
                    "type": "string",
                    "description": "Sample text to classify"
                }
            },
            "required": ["input"],
            "additionalProperties": false
        }
    });
    if include_annotations {
        detect_entry["annotations"] = build_tool_annotations(true);
    }
    if include_output_schema {
        detect_entry["outputSchema"] = generic_output_schema();
    }
    tools.push(detect_entry);

    tools
}

fn require_string_arg<'a>(args: &'a Map<String, Value>, key: &str) -> Result<&'a str, String> {
    match args.get(key) {
        Some(Value::String(s)) => Ok(s.as_str()),
        Some(_) => Err(format!("Invalid params: `{key}` must be a string")),
        None => Err(format!("Invalid params: missing required argument `{key}`")),
    }
}

fn optional_string_arg<'a>(args: &'a Map<String, Value>, key: &str) -> Result<&'a str, String> {
    match args.get(key) {
        None => Ok(""),
        Some(Value::String(s)) => Ok(s.as_str()),
        Some(_) => Err(format!("Invalid params: `{key}` must be a string")),
    }
}

fn reject_unknown_keys(args: &Map<String, Value>, allowed: &[&str]) -> Result<(), String> {
    for key in args.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("Invalid params: unknown argument `{key}`"));
        }
    }
    Ok(())
}

fn handle_tool_call(
    req_id: Value,
    params: &Value,
    registry: &ToolRegistry,
    ctx: &CallContext,
    cancel: &CancellationToken,
) -> Value {
    let raw_name = match params.get("name").and_then(Value::as_str) {
        Some(n) => n,
        None => {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: missing `name` in tools/call",
            )
        }
    };

    let empty_map = Map::new();
    let args = match params.get("arguments") {
        None | Some(Value::Null) => &empty_map,
        Some(Value::Object(map)) => map,
        Some(_) => {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: `arguments` must be a JSON object",
            );
        }
    };

    let emit_structured = ctx.emit_structured;

    if raw_name == "ferkit_pipeline" {
        if let Err(msg) = reject_unknown_keys(args, &["recipe", "input"]) {
            return rpc_err(req_id, -32602, msg);
        }
        let recipe = match require_string_arg(args, "recipe") {
            Ok(s) => s,
            Err(msg) => return rpc_err(req_id, -32602, msg),
        };
        let input = match require_string_arg(args, "input") {
            Ok(s) => s,
            Err(msg) => return rpc_err(req_id, -32602, msg),
        };
        let pipeline = match Pipeline::parse(recipe) {
            Ok(p) => p,
            Err(err) => return tool_result_err(req_id, err.to_string()),
        };

        // Enforce `--categories` policy on every step before executing anything.
        for (idx, step) in pipeline.steps().iter().enumerate() {
            if let Some(tool) = registry.get(&step.tool_id) {
                if !ctx.category_allowed(tool.category()) {
                    return rpc_err(
                        req_id,
                        -32602,
                        format!(
                            "step #{} tool '{}' ({}) is disallowed by --categories policy",
                            idx + 1,
                            tool.id(),
                            tool.category().slug()
                        ),
                    );
                }
            }
        }

        return match pipeline.execute_with_trace(
            registry,
            &ToolInput::from_text(input),
            cancel,
            false,
        ) {
            Ok(rep) => tool_result_ok(req_id, &rep.final_output, emit_structured),
            Err(err) => tool_result_err(req_id, err.to_string()),
        };
    }

    if raw_name == "ferkit_detect" {
        if let Err(msg) = reject_unknown_keys(args, &["input"]) {
            return rpc_err(req_id, -32602, msg);
        }
        let input = match require_string_arg(args, "input") {
            Ok(s) => s,
            Err(msg) => return rpc_err(req_id, -32602, msg),
        };
        let matches: Vec<_> = SmartDetector::detect(registry, input)
            .into_iter()
            .filter(|m| ctx.category_allowed(m.category))
            .collect();
        let structured = serde_json::to_value(&matches).unwrap_or(Value::Null);
        let text = serde_json::to_string_pretty(&structured).unwrap_or_default();
        let out = ToolOutput::with_structured(text, structured);
        return tool_result_ok(req_id, &out, emit_structured);
    }

    let lookup_id = raw_name
        .strip_prefix("ferkit_")
        .unwrap_or(raw_name)
        .replace('_', "-");
    let Some(tool) = registry.get(&lookup_id) else {
        return rpc_err(req_id, -32602, format!("Unknown FerKit tool `{raw_name}`"));
    };
    if !ctx.category_allowed(tool.category()) {
        return rpc_err(
            req_id,
            -32602,
            format!(
                "Tool `{raw_name}` is excluded by active MCP category filter (`{}`)",
                tool.category().slug()
            ),
        );
    }

    let reserved_keys: &[&str] = if tool.is_two_pane() {
        &["left", "right"]
    } else {
        &["input"]
    };

    let tool_input = if tool.is_two_pane() {
        let left = match require_string_arg(args, "left") {
            Ok(s) => s,
            Err(msg) => return rpc_err(req_id, -32602, msg),
        };
        let right = match require_string_arg(args, "right") {
            Ok(s) => s,
            Err(msg) => return rpc_err(req_id, -32602, msg),
        };
        ToolInput::from_pair(left, right)
    } else if tool.accepts_empty_input() {
        let input = match optional_string_arg(args, "input") {
            Ok(s) => s,
            Err(msg) => return rpc_err(req_id, -32602, msg),
        };
        ToolInput::from_text(input)
    } else {
        let input = match require_string_arg(args, "input") {
            Ok(s) => s,
            Err(msg) => return rpc_err(req_id, -32602, msg),
        };
        ToolInput::from_text(input)
    };

    let schema = tool.options_schema();
    let opts = match ToolOptions::from_json_object(&schema, args, reserved_keys) {
        Ok(o) => o,
        Err(err) => return rpc_err(req_id, -32602, format!("Invalid params: {err}")),
    };

    match tool.execute(&tool_input, &opts, cancel) {
        Ok(out) => tool_result_ok(req_id, &out, emit_structured),
        Err(err) => tool_result_err(req_id, err.to_string()),
    }
}

fn tool_result_ok(req_id: Value, out: &ToolOutput, emit_structured: bool) -> Value {
    let resolved_image = out
        .resolved_binary()
        .filter(|(_, mime)| mime.starts_with("image/"));

    let attachment = out.binary.as_ref().filter(|b| {
        matches!(
            b.mime.as_str(),
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
                | "application/vnd.oasis.opendocument.spreadsheet"
                | "application/zip"
                | "application/pdf"
                | "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        )
    });
    let content = if let Some(file) = attachment {
        if file.bytes.len() > 6 * 1024 * 1024 {
            return tool_result_err(req_id, "File exceeds the 6 MiB MCP attachment limit".into());
        }
        json!([{"type":"text","text":format!("data:{};base64,{}",file.mime,STANDARD.encode(&file.bytes))}])
    } else if let Some((bytes, mime)) = &resolved_image {
        if bytes.len() > 6 * 1024 * 1024 {
            return tool_result_err(
                req_id,
                "Image exceeds the 6 MiB MCP attachment limit".into(),
            );
        }
        json!([
            {
                "type": "image",
                "data": STANDARD.encode(bytes.as_ref()),
                "mimeType": mime.as_ref()
            }
        ])
    } else {
        json!([
            {
                "type": "text",
                "text": out.text
            }
        ])
    };

    let mut result = json!({
        "content": content,
        "isError": false
    });
    if emit_structured {
        let payload = if let Some((bytes, mime)) = &resolved_image {
            // Avoid duplicating large inline Base64 image blobs inside `structuredContent`
            // when the image is already transmitted as native MCP `ImageContent`.
            match out.structured.clone() {
                Some(Value::Object(mut map)) => {
                    map.remove("data_uri");
                    map.remove("base64");
                    map.remove("image_base64");
                    map.retain(|_, v| !v.as_str().is_some_and(|s| s.starts_with("data:image/")));
                    map.entry("mime_type".to_owned())
                        .or_insert_with(|| Value::String(mime.as_ref().to_owned()));
                    map.entry("byte_len".to_owned())
                        .or_insert_with(|| json!(bytes.len()));
                    map.insert(
                        "content_encoding".to_owned(),
                        Value::String("mcp_image_content".to_owned()),
                    );
                    Value::Object(map)
                }
                _ => json!({
                    "kind": "image",
                    "mime_type": mime.as_ref(),
                    "byte_len": bytes.len(),
                    "content_encoding": "mcp_image_content",
                }),
            }
        } else {
            out.structured
                .clone()
                .unwrap_or_else(|| Value::String(out.text.clone()))
        };
        result["structuredContent"] = json!({ "result": payload });
    }
    rpc_ok(req_id, result)
}

fn tool_result_err(req_id: Value, message: String) -> Value {
    rpc_ok(
        req_id,
        json!({
            "content": [
                {
                    "type": "text",
                    "text": message
                }
            ],
            "isError": true
        }),
    )
}

fn rpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn rpc_err(id: Value, code: i32, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn init_session(session: &mut McpSession, reg: &ToolRegistry, version: &str) -> Value {
        session
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 0,
                    "method": "initialize",
                    "params": { "protocolVersion": version }
                }),
                reg,
            )
            .expect("initialize returns response")
    }

    #[test]
    fn mcp_initialize_negotiation_list_and_call_roundtrip() {
        let reg = ToolRegistry::with_builtin_tools();
        let mut session = McpSession::new();

        // Calling tools/list before initialize must return -32002
        let pre_init = session
            .handle_message(
                &json!({ "jsonrpc": "2.0", "id": 100, "method": "tools/list" }),
                &reg,
            )
            .unwrap();
        assert_eq!(pre_init["error"]["code"], -32002);

        let init_resp = session
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "initialize",
                    "params": { "protocolVersion": "2025-06-18" }
                }),
                &reg,
            )
            .expect("initialize returns response");
        assert_eq!(init_resp["result"]["serverInfo"]["name"], "ferkit");
        assert_eq!(init_resp["result"]["protocolVersion"], "2025-06-18");

        // Unknown future/bogus protocol version falls back to server's latest supported revision
        let fallback_resp = handle_rpc_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 99,
                "method": "initialize",
                "params": { "protocolVersion": "1999-01-01" }
            }),
            &reg,
        )
        .unwrap();
        assert_eq!(
            fallback_resp["result"]["protocolVersion"],
            DEFAULT_PROTOCOL_VERSION
        );

        assert!(session
            .handle_message(
                &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
                &reg
            )
            .is_none());

        let list_resp = session
            .handle_message(
                &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
                &reg,
            )
            .unwrap();
        let tools = list_resp["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), ferkit_core::FULL_TOOL_COUNT + 2);

        // Verify annotations and outputSchema on 2025-06-18
        let json_fmt = tools
            .iter()
            .find(|t| t["name"] == "ferkit_json_format")
            .unwrap();
        assert_eq!(json_fmt["annotations"]["readOnlyHint"], true);
        assert_eq!(json_fmt["annotations"]["destructiveHint"], false);
        assert_eq!(json_fmt["annotations"]["idempotentHint"], true);
        assert_eq!(json_fmt["annotations"]["openWorldHint"], false);
        assert!(json_fmt["outputSchema"].is_object());

        let id_gen = tools.iter().find(|t| t["name"] == "ferkit_id_gen").unwrap();
        assert_eq!(id_gen["annotations"]["idempotentHint"], false);

        // Verify two-pane tools expose `left` + `right` schema automatically via `is_two_pane()`
        for two_pane_name in [
            "ferkit_text_diff",
            "ferkit_json_diff",
            "ferkit_json_patch_apply",
            "ferkit_list_compare",
            "ferkit_json_schema_validate",
            "ferkit_text_similarity",
            "ferkit_text_template",
            "ferkit_yaml_diff",
            "ferkit_code_diff",
            "ferkit_openapi_diff",
            "ferkit_csv_diff",
            "ferkit_image_diff",
            "ferkit_image_watermark",
            "ferkit_csv_join",
            "ferkit_file_compare",
            "ferkit_sql_bind",
            "ferkit_env_diff",
        ] {
            let t = tools
                .iter()
                .find(|t| t["name"] == two_pane_name)
                .unwrap_or_else(|| panic!("missing {two_pane_name}"));
            assert_eq!(t["inputSchema"]["required"], json!(["left", "right"]));
        }

        // Verify category-filtered MCP session exposes only requested categories + meta-tools
        let mut scoped = McpSession::with_categories(Some(vec![ToolCategory::TimeSchedule]));
        init_session(&mut scoped, &reg, "2025-06-18");
        let scoped_list = scoped
            .handle_message(
                &json!({ "jsonrpc": "2.0", "id": 10, "method": "tools/list" }),
                &reg,
            )
            .unwrap();
        let scoped_tools = scoped_list["result"]["tools"].as_array().unwrap();
        // 5 TimeSchedule tools + ferkit_pipeline + ferkit_detect
        assert_eq!(scoped_tools.len(), 7);
        let blocked_call = scoped
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 11,
                    "method": "tools/call",
                    "params": {
                        "name": "ferkit_json_format",
                        "arguments": { "input": "{}" }
                    }
                }),
                &reg,
            )
            .unwrap();
        assert_eq!(blocked_call["error"]["code"], -32602);

        // Verify ferkit_pipeline cannot bypass --categories policy
        let blocked_pipe = scoped
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 12,
                    "method": "tools/call",
                    "params": {
                        "name": "ferkit_pipeline",
                        "arguments": { "recipe": "hash", "input": "secret" }
                    }
                }),
                &reg,
            )
            .unwrap();
        assert_eq!(blocked_pipe["error"]["code"], -32602);
        assert!(blocked_pipe["error"]["message"]
            .as_str()
            .unwrap()
            .contains("disallowed by --categories policy"));

        // Verify timestamp tool marks input as optional via accepts_empty_input()
        let ts_tool = tools
            .iter()
            .find(|t| t["name"] == "ferkit_timestamp")
            .unwrap();
        assert_eq!(ts_tool["inputSchema"]["required"], json!([]));

        let call_resp = session
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": {
                        "name": "ferkit_ip_cidr",
                        "arguments": { "input": "10.20.30.5/24" }
                    }
                }),
                &reg,
            )
            .unwrap();
        assert_eq!(call_resp["result"]["isError"], false);
        assert_eq!(
            call_resp["result"]["structuredContent"]["result"]["usable_hosts"],
            254
        );

        // Verify image output returns standard MCP ImageContent
        let qr_resp = session
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 5,
                    "method": "tools/call",
                    "params": {
                        "name": "ferkit_qr_generate",
                        "arguments": { "input": "https://ferkit.dev", "render": "png-data-uri" }
                    }
                }),
                &reg,
            )
            .unwrap();
        assert_eq!(qr_resp["result"]["isError"], false);
        assert_eq!(qr_resp["result"]["content"][0]["type"], "image");
        assert_eq!(qr_resp["result"]["content"][0]["mimeType"], "image/png");
        assert!(!qr_resp["result"]["content"][0]["data"]
            .as_str()
            .unwrap()
            .is_empty());

        // Generator tool without required `input` parameter
        let lorem_resp = session
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": {
                        "name": "ferkit_lorem_gen",
                        "arguments": { "mode": "mock-users-json", "count": 2 }
                    }
                }),
                &reg,
            )
            .unwrap();
        assert_eq!(lorem_resp["result"]["isError"], false);
        assert_eq!(
            lorem_resp["result"]["structuredContent"]["result"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn mcp_2024_11_05_omits_structured_content_and_annotations() {
        let reg = ToolRegistry::with_builtin_tools();
        let mut session = McpSession::new();
        let init = init_session(&mut session, &reg, "2024-11-05");
        assert_eq!(init["result"]["protocolVersion"], "2024-11-05");

        let list = session
            .handle_message(
                &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
                &reg,
            )
            .unwrap();
        let first = &list["result"]["tools"][0];
        assert!(first.get("annotations").is_none());
        assert!(first.get("outputSchema").is_none());

        let call = session
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "ferkit_ip_cidr",
                        "arguments": { "input": "10.20.30.5/24" }
                    }
                }),
                &reg,
            )
            .unwrap();
        assert_eq!(call["result"]["isError"], false);
        assert!(call["result"].get("structuredContent").is_none());
    }

    #[test]
    fn mcp_strict_validation_returns_jsonrpc_errors() {
        let reg = ToolRegistry::with_builtin_tools();
        let mut session = McpSession::new();
        init_session(&mut session, &reg, "2025-06-18");

        // Missing jsonrpc 2.0 -> -32600
        let bad_ver = session
            .handle_message(&json!({ "id": 1, "method": "ping" }), &reg)
            .unwrap();
        assert_eq!(bad_ver["error"]["code"], -32600);

        // Missing required `input` -> -32602
        let missing_input = session
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "ferkit_json_format",
                        "arguments": {}
                    }
                }),
                &reg,
            )
            .unwrap();
        assert_eq!(missing_input["error"]["code"], -32602);

        // Wrong option type (indent: true instead of integer) -> -32602
        let wrong_type = session
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": {
                        "name": "ferkit_json_format",
                        "arguments": { "input": "{}", "indent": true }
                    }
                }),
                &reg,
            )
            .unwrap();
        assert_eq!(wrong_type["error"]["code"], -32602);

        // Unknown argument (additionalProperties: false) -> -32602
        let unknown_arg = session
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": {
                        "name": "ferkit_json_format",
                        "arguments": { "input": "{}", "bogus": 123 }
                    }
                }),
                &reg,
            )
            .unwrap();
        assert_eq!(unknown_arg["error"]["code"], -32602);
    }
}
