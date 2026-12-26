//! Integration tests for FerKit MCP Server v2:
//! - Sandboxed local file/dir/multi-file reads (`--allow-dir`) and symlink/`..` escape rejection
//! - Atomic local file writes (`--allow-write-dir`), SHA-256 summary, and `readOnlyHint: false`
//! - Project recipes, MCP `prompts/list` & `prompts/get`, `ferkit_list_recipes`, and extended `ferkit_pipeline`
//! - `notifications/progress` over line-delimited stdio and binary `ferkit_detect`
//! - Zero-dependency local Streamable HTTP transport (`POST`/`DELETE`/`GET` `/mcp` + `Origin` validation)

#[allow(dead_code)]
#[path = "../src/mcp/mod.rs"]
mod mcp;

use std::fmt::Write as _;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use ferkit_core::{CancellationToken, ToolCategory, ToolInput, ToolOptions, ToolRegistry};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use mcp::{
    bind_http_listener, is_allowed_origin, render_client_config_with_options, run_stdio_with_io,
    serve_http_listener, validate_loopback_bind, ClientConfigOptions, McpMode, McpProfile,
    McpServerConfig, McpSession, PathSandbox,
};

fn init_session(session: &mut McpSession, reg: &ToolRegistry) -> Value {
    session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 0,
                "method": "initialize",
                "params": { "protocolVersion": "2025-06-18" }
            }),
            reg,
        )
        .expect("initialize returns response")
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn sample_pdf_bytes(reg: &ToolRegistry) -> Vec<u8> {
    let tool = reg.get("pdf-inspect").expect("pdf-inspect registered");
    let sample = tool.sample_input().expect("pdf-inspect sample");
    let b64 = sample
        .left
        .split_once(";base64,")
        .map(|(_, rest)| rest)
        .expect("data URI sample");
    STANDARD.decode(b64).expect("valid sample PDF base64")
}

fn generate_png_bytes(reg: &ToolRegistry, payload: &str) -> Vec<u8> {
    let qr = reg.get("qr-generate").expect("qr-generate registered");
    let mut opts = ToolOptions::default();
    opts.insert(
        "render",
        ferkit_core::OptionValue::Text("png-data-uri".to_owned()),
    );
    let out = qr
        .execute(
            &ToolInput::from_text(payload),
            &opts,
            &CancellationToken::new(),
        )
        .expect("qr-generate succeeds");
    let (bytes, mime) = out.resolved_binary().expect("PNG binary output");
    assert_eq!(mime, "image/png");
    bytes.into_owned()
}

struct SharedBufWriter(Arc<Mutex<Vec<u8>>>);

impl Write for SharedBufWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut guard = self.0.lock().unwrap();
        guard.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn send_raw_http(addr: std::net::SocketAddr, request: &str) -> (u16, String, String) {
    let mut stream = TcpStream::connect(addr).expect("connect to local MCP HTTP server");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("set read timeout");
    stream
        .write_all(request.as_bytes())
        .expect("write HTTP request");
    stream.flush().expect("flush HTTP request");

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("read HTTP response");
    let text = String::from_utf8(raw).expect("UTF-8 HTTP response");
    let (head, body) = text.split_once("\r\n\r\n").expect("HTTP header/body split");
    let status_line = head.lines().next().expect("HTTP status line");
    let code: u16 = status_line
        .split_whitespace()
        .nth(1)
        .expect("HTTP status code")
        .parse()
        .expect("numeric status code");
    (code, head.to_owned(), body.to_owned())
}

fn extract_header(head: &str, name: &str) -> Option<String> {
    head.lines().skip(1).find_map(|line| {
        let (k, v) = line.split_once(':')?;
        if k.trim().eq_ignore_ascii_case(name) {
            Some(v.trim().to_owned())
        } else {
            None
        }
    })
}

#[test]
fn sandbox_read_supports_multi_file_dir_and_binary_pair_and_rejects_escapes() {
    let reg = ToolRegistry::with_builtin_tools();
    let allowed = tempfile::tempdir().expect("create allowed dir");
    let outside = tempfile::tempdir().expect("create outside dir");

    // 1. Default session (no allow_dirs) keeps readOnlyHint: true and rejects file_path
    let mut default_session = McpSession::new();
    init_session(&mut default_session, &reg);
    let default_reject = default_session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_hash",
                    "arguments": { "file_path": "/etc/hosts" }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(default_reject["error"]["code"], -32602);

    // Prepare sandboxed fixtures
    let pdf_bytes = sample_pdf_bytes(&reg);
    let pdf_a = allowed.path().join("a.pdf");
    let pdf_b = allowed.path().join("b.pdf");
    fs::write(&pdf_a, &pdf_bytes).unwrap();
    fs::write(&pdf_b, &pdf_bytes).unwrap();

    let dup_dir = allowed.path().join("dups");
    fs::create_dir_all(dup_dir.join("nested")).unwrap();
    fs::write(dup_dir.join("one.txt"), b"identical-content").unwrap();
    fs::write(dup_dir.join("nested/two.txt"), b"identical-content").unwrap();
    fs::write(dup_dir.join("unique.txt"), b"different").unwrap();

    let png_a = allowed.path().join("qr_a.png");
    let png_b = allowed.path().join("qr_b.png");
    fs::write(&png_a, generate_png_bytes(&reg, "ferkit-alpha")).unwrap();
    fs::write(&png_b, generate_png_bytes(&reg, "ferkit-beta")).unwrap();

    let secret_file = outside.path().join("secret.txt");
    fs::write(&secret_file, b"top-secret").unwrap();

    let config = McpServerConfig {
        allow_dirs: vec![allowed.path().to_path_buf()],
        ..Default::default()
    };
    let sandbox = PathSandbox::from_dirs(&config.allow_dirs, &config.allow_write_dirs).unwrap();
    let mut session = McpSession::from_server_config(&config, sandbox);
    init_session(&mut session, &reg);

    // 2. pdf-merge with `file_paths`
    let merge_resp = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_pdf_merge",
                    "arguments": {
                        "file_paths": [
                            pdf_a.to_str().unwrap(),
                            pdf_b.to_str().unwrap()
                        ]
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(merge_resp["result"]["isError"], false);
    assert_eq!(merge_resp["result"]["content"][0]["type"], "resource");
    assert_eq!(
        merge_resp["result"]["content"][0]["resource"]["uri"],
        "ferkit://output/result.pdf"
    );

    // 3. duplicate-files with `dir_path`
    let dup_resp = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 11,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_duplicate_files",
                    "arguments": {
                        "dir_path": dup_dir.to_str().unwrap()
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(dup_resp["result"]["isError"], false);
    assert_eq!(
        dup_resp["result"]["structuredContent"]["result"]["group_count"],
        1
    );

    // 4. image-diff with `left_path` + `right_path` (and mixed `left_path` + inline `right`)
    let img_diff_resp = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 12,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_image_diff",
                    "arguments": {
                        "left_path": png_a.to_str().unwrap(),
                        "right_path": png_b.to_str().unwrap()
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(img_diff_resp["result"]["isError"], false);

    let png_b_uri = format!(
        "data:image/png;base64,{}",
        STANDARD.encode(fs::read(&png_b).unwrap())
    );
    let mixed_diff = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 13,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_image_diff",
                    "arguments": {
                        "left_path": png_a.to_str().unwrap(),
                        "right": png_b_uri
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(mixed_diff["result"]["isError"], false);

    // 5. `..` traversal escaping --allow-dir must be rejected with -32602
    let traversal = allowed
        .path()
        .join("..")
        .join(outside.path().file_name().unwrap())
        .join("secret.txt");
    let trav_resp = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 14,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_hash",
                    "arguments": { "file_path": traversal.to_str().unwrap() }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(trav_resp["error"]["code"], -32602);

    // 6. Symlink inside --allow-dir pointing outside must be rejected with -32602
    #[cfg(unix)]
    {
        let escape_link = allowed.path().join("escape_link.txt");
        std::os::unix::fs::symlink(&secret_file, &escape_link).unwrap();
        let sym_resp = session
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 15,
                    "method": "tools/call",
                    "params": {
                        "name": "ferkit_hash",
                        "arguments": { "file_path": escape_link.to_str().unwrap() }
                    }
                }),
                &reg,
            )
            .unwrap();
        assert_eq!(sym_resp["error"]["code"], -32602);
    }
}

#[test]
fn sandbox_write_persists_atomically_with_sha256_and_flips_readonly_hint() {
    let reg = ToolRegistry::with_builtin_tools();
    let out_dir = tempfile::tempdir().expect("create write dir");
    let outside = tempfile::tempdir().expect("create outside dir");

    let config = McpServerConfig {
        allow_write_dirs: vec![out_dir.path().to_path_buf()],
        ..Default::default()
    };
    let sandbox = PathSandbox::from_dirs(&config.allow_dirs, &config.allow_write_dirs).unwrap();
    let mut session = McpSession::from_server_config(&config, sandbox);
    init_session(&mut session, &reg);

    // tools/list must advertise readOnlyHint: false when allow_write_dirs is non-empty
    let list_resp = session
        .handle_message(
            &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            &reg,
        )
        .unwrap();
    let qr_tool = list_resp["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "ferkit_qr_generate")
        .unwrap();
    assert_eq!(qr_tool["annotations"]["readOnlyHint"], false);
    assert!(qr_tool["inputSchema"]["properties"]["output_path"].is_object());

    // Atomic write of binary PNG output + compact sha256 summary
    let target_png = out_dir.path().join("qr_out.png");
    let call_resp = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_qr_generate",
                    "arguments": {
                        "input": "ferkit-qr-payload",
                        "render": "png-data-uri",
                        "output_path": target_png.to_str().unwrap()
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(call_resp["result"]["isError"], false);
    let summary = &call_resp["result"]["structuredContent"]["result"];
    let written_bytes = fs::read(&target_png).expect("PNG written to output_path");
    assert!(written_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(summary["byte_len"], written_bytes.len());
    assert_eq!(summary["mime_type"], "image/png");
    assert_eq!(summary["sha256"], sha256_hex(&written_bytes));

    // Reject writing outside --allow-write-dir
    let escaped_out = outside.path().join("nope.txt");
    let escape_resp = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_base64_encode",
                    "arguments": {
                        "input": "hello",
                        "output_path": escaped_out.to_str().unwrap()
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(escape_resp["error"]["code"], -32602);

    // Reject symlink target escaping write root
    #[cfg(unix)]
    {
        let bad_target = outside.path().join("victim.txt");
        fs::write(&bad_target, b"keep").unwrap();
        let sym_out = out_dir.path().join("sym_out.txt");
        std::os::unix::fs::symlink(&bad_target, &sym_out).unwrap();
        let sym_resp = session
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": {
                        "name": "ferkit_base64_encode",
                        "arguments": {
                            "input": "overwrite",
                            "output_path": sym_out.to_str().unwrap()
                        }
                    }
                }),
                &reg,
            )
            .unwrap();
        assert_eq!(sym_resp["error"]["code"], -32602);
        assert_eq!(fs::read(&bad_target).unwrap(), b"keep");
    }

    // Verify render_client_config_with_options embeds v2 flags
    let cfg = render_client_config_with_options(
        "cursor",
        &ClientConfigOptions {
            categories: &[],
            profile: Some(McpProfile::Minimal),
            mode: McpMode::Router,
            allow_dirs: &[out_dir.path().to_path_buf()],
            allow_write_dirs: &[out_dir.path().to_path_buf()],
            recipes_dir: Some(out_dir.path()),
        },
    )
    .unwrap();
    let parsed: Value = serde_json::from_str(&cfg).unwrap();
    let args: Vec<&str> = parsed["mcpServers"]["ferkit"]["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(args.contains(&"--allow-dir"));
    assert!(args.contains(&"--allow-write-dir"));
    assert!(args.contains(&"--recipes-dir"));
}

#[test]
fn project_recipes_prompts_and_extended_pipeline_work_end_to_end() {
    let reg = ToolRegistry::with_builtin_tools();
    let project_dir = tempfile::tempdir().expect("create project root");
    let recipes_dir = project_dir.path().join(".ferkit").join("recipes");
    fs::create_dir_all(&recipes_dir).unwrap();

    fs::write(
        recipes_dir.join("clean-json.json"),
        json!({
            "name": "clean-json",
            "steps": ["json-format"],
            "step_args": ["sort_keys=true indent=2"]
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        recipes_dir.join("hash-only.json"),
        json!({
            "name": "hash-only",
            "steps": ["hash"],
            "step_args": ["algorithm=sha256"]
        })
        .to_string(),
    )
    .unwrap();

    // Router mode scoped to JsonData only -> filters out `hash-only` (CryptoAuth)
    let config = McpServerConfig {
        allowed_categories: Some(vec![ToolCategory::JsonData]),
        mode: McpMode::Router,
        recipes_dir: Some(project_dir.path().to_path_buf()),
        ..Default::default()
    };
    let mut session = McpSession::from_server_config(&config, PathSandbox::default());
    let init = init_session(&mut session, &reg);
    assert_eq!(
        init["result"]["capabilities"]["prompts"]["listChanged"],
        false
    );

    // Router mode exposes 8 compact meta-tools (including Airlock seal & apply)
    let list_tools = session
        .handle_message(
            &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            &reg,
        )
        .unwrap();
    let router_tools = list_tools["result"]["tools"].as_array().unwrap();
    assert_eq!(router_tools.len(), 8);
    assert!(router_tools
        .iter()
        .any(|t| t["name"] == "ferkit_airlock_seal"));
    assert!(router_tools
        .iter()
        .any(|t| t["name"] == "ferkit_airlock_apply"));

    // prompts/list exposes only `clean-json`
    let prompts_list = session
        .handle_message(
            &json!({ "jsonrpc": "2.0", "id": 2, "method": "prompts/list" }),
            &reg,
        )
        .unwrap();
    let prompts = prompts_list["result"]["prompts"].as_array().unwrap();
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0]["name"], "clean-json");

    // prompts/get returns actionable user message
    let prompt_get = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "prompts/get",
                "params": {
                    "name": "clean-json",
                    "arguments": { "input": "{\"b\":1,\"a\":2}" }
                }
            }),
            &reg,
        )
        .unwrap();
    let msg_text = prompt_get["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap();
    assert!(msg_text.contains("clean-json"));
    assert!(msg_text.contains("ferkit_pipeline"));

    // ferkit_list_recipes returns the allowed project recipe
    let list_recipes = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": { "name": "ferkit_list_recipes", "arguments": {} }
            }),
            &reg,
        )
        .unwrap();
    let listed = list_recipes["result"]["structuredContent"]["result"]
        .as_array()
        .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["name"], "clean-json");

    // ferkit_pipeline with recipe_name + overrides + include_trace
    let pipe_resp = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_pipeline",
                    "arguments": {
                        "recipe_name": "clean-json",
                        "input": "{\"b\":1,\"a\":2}",
                        "overrides": { "1.indent": 4 },
                        "include_trace": true
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(pipe_resp["result"]["isError"], false);
    let formatted_text = pipe_resp["result"]["content"][0]["text"].as_str().unwrap();
    assert!(formatted_text.contains("    \"a\": 2"));
    let trace = &pipe_resp["result"]["structuredContent"]["result"]["trace"];
    assert_eq!(trace["steps"].as_array().unwrap().len(), 1);
    assert_eq!(trace["steps"][0]["tool_id"], "json-format");

    // ferkit_search_tools returns enriched metadata fields
    let search_resp = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_search_tools",
                    "arguments": { "query": "json-format", "limit": 5 }
                }
            }),
            &reg,
        )
        .unwrap();
    let first = &search_resp["result"]["structuredContent"]["result"][0];
    assert!(first.get("aliases").is_some());
    assert!(first.get("accepts_binary_pair").is_some());
    assert!(first.get("accepts_directory").is_some());
    assert!(first.get("accepts_multi_file_manifest").is_some());
    assert_eq!(first["supports_file_path"], false);
}

#[test]
fn progress_notifications_and_binary_file_detect_work() {
    let reg = ToolRegistry::with_builtin_tools();
    let dir = tempfile::tempdir().expect("create temp dir");
    let png_path = dir.path().join("sample.png");
    fs::write(&png_path, generate_png_bytes(&reg, "ferkit-detect")).unwrap();

    let requests = [
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2025-06-18" }
        })
        .to_string(),
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "ferkit_pipeline",
                "arguments": {
                    "recipe": "url-decode | base64-decode | json-format sort_keys=true",
                    "input": "eyJiIjoxLCJhIjoyfQ%3D%3D"
                },
                "_meta": { "progressToken": "pipe-tok-1" }
            }
        })
        .to_string(),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "ferkit_detect",
                "arguments": {
                    "file_path": png_path.to_str().unwrap()
                }
            }
        })
        .to_string(),
    ];

    let input_stream = format!("{}\n", requests.join("\n"));
    let output_buf = Arc::new(Mutex::new(Vec::<u8>::new()));
    let config = McpServerConfig {
        allow_dirs: vec![dir.path().to_path_buf()],
        jobs: 1,
        ..Default::default()
    };

    run_stdio_with_io(
        &reg,
        &config,
        Cursor::new(input_stream.into_bytes()),
        Box::new(SharedBufWriter(Arc::clone(&output_buf))),
    )
    .expect("stdio loop completes cleanly");

    let raw_out = String::from_utf8(output_buf.lock().unwrap().clone()).unwrap();
    let frames: Vec<Value> = raw_out
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("valid JSON-RPC frame"))
        .collect();

    let progress_frames: Vec<&Value> = frames
        .iter()
        .filter(|f| f.get("method").and_then(Value::as_str) == Some("notifications/progress"))
        .collect();
    assert_eq!(progress_frames.len(), 3);
    for (idx, pf) in progress_frames.iter().enumerate() {
        assert_eq!(pf["params"]["progressToken"], "pipe-tok-1");
        assert_eq!(pf["params"]["progress"], idx + 1);
        assert_eq!(pf["params"]["total"], 3);
    }

    let detect_resp = frames
        .iter()
        .find(|f| f.get("id") == Some(&json!(3)))
        .expect("detect response present");
    assert_eq!(detect_resp["result"]["isError"], false);
    let matches = detect_resp["result"]["structuredContent"]["result"]
        .as_array()
        .unwrap();
    assert!(
        !matches.is_empty(),
        "binary PNG file_path should yield SmartDetector matches"
    );
}

#[test]
fn streamable_http_transport_lifecycle_and_security_guards() {
    // Loopback bind validation
    assert!(validate_loopback_bind("127.0.0.1:0").is_ok());
    assert!(validate_loopback_bind("[::1]:8080").is_ok());
    assert!(validate_loopback_bind("localhost:8080").is_ok());
    assert!(validate_loopback_bind("0.0.0.0:8080").is_err());
    assert!(validate_loopback_bind("192.168.1.5:8080").is_err());

    // Origin validation (DNS-rebinding guard)
    let ok_local = concat!("http://", "localhost");
    let ok_local_port = concat!("http://", "localhost:3000");
    let ok_ipv4 = concat!("http://", "127.0.0.1:8080");
    let ok_ipv6 = concat!("http://", "[::1]:9000");
    let bad_remote = concat!("http://", "untrusted.invalid");
    let bad_prefix_spoof = concat!("http://", "localhost.invalid");
    let bad_scheme = concat!("https://", "localhost:3000");

    assert!(is_allowed_origin(ok_local));
    assert!(is_allowed_origin(ok_local_port));
    assert!(is_allowed_origin(ok_ipv4));
    assert!(is_allowed_origin(ok_ipv6));
    assert!(!is_allowed_origin(bad_remote));
    assert!(!is_allowed_origin(bad_prefix_spoof));
    assert!(!is_allowed_origin(bad_scheme));

    let (listener, addr) = bind_http_listener("127.0.0.1:0").expect("bind loopback ephemeral port");
    let shutdown = Arc::new(AtomicBool::new(false));
    let shutdown_bg = Arc::clone(&shutdown);

    let server_thread = std::thread::spawn(move || {
        let reg = ToolRegistry::with_builtin_tools();
        let config = McpServerConfig {
            jobs: 2,
            ..Default::default()
        };
        serve_http_listener(&reg, &config, listener, Some(shutdown_bg)).unwrap();
    });

    // 1. Disallowed Origin -> 403 Forbidden
    let bad_origin_body = json!({"jsonrpc":"2.0","id":1,"method":"ping"}).to_string();
    let bad_origin_req = format!(
        "POST /mcp HTTP/1.1\r\nHost: {addr}\r\nOrigin: {bad_remote}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        bad_origin_body.len(),
        bad_origin_body
    );
    let (code, _, _) = send_raw_http(addr, &bad_origin_req);
    assert_eq!(code, 403);

    // 2. GET /mcp -> 405 Method Not Allowed
    let (code, _, _) = send_raw_http(addr, &format!("GET /mcp HTTP/1.1\r\nHost: {addr}\r\n\r\n"));
    assert_eq!(code, 405);

    // 3. Unknown path -> 404 Not Found
    let (code, _, _) = send_raw_http(addr, &format!("GET /nope HTTP/1.1\r\nHost: {addr}\r\n\r\n"));
    assert_eq!(code, 404);

    // 4. POST /mcp initialize -> 200 OK + Mcp-Session-Id
    let init_body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "protocolVersion": "2025-06-18" }
    })
    .to_string();
    let init_req = format!(
        "POST /mcp HTTP/1.1\r\nHost: {addr}\r\nOrigin: {ok_local_port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        init_body.len(),
        init_body
    );
    let (code, head, body) = send_raw_http(addr, &init_req);
    assert_eq!(code, 200);
    let session_id = extract_header(&head, "mcp-session-id").expect("Mcp-Session-Id header");
    assert!(!session_id.is_empty());
    let init_json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(init_json["result"]["protocolVersion"], "2025-06-18");

    // 5. POST /mcp notification -> 202 Accepted
    let notif_body = json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized"
    })
    .to_string();
    let notif_req = format!(
        "POST /mcp HTTP/1.1\r\nHost: {addr}\r\nMcp-Session-Id: {session_id}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        notif_body.len(),
        notif_body
    );
    let (code, _, _) = send_raw_http(addr, &notif_req);
    assert_eq!(code, 202);

    // 6. POST /mcp tools/list -> 200 OK
    let list_body = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }).to_string();
    let list_req = format!(
        "POST /mcp HTTP/1.1\r\nHost: {addr}\r\nMcp-Session-Id: {session_id}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        list_body.len(),
        list_body
    );
    let (code, _, body) = send_raw_http(addr, &list_req);
    assert_eq!(code, 200);
    let list_json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        list_json["result"]["tools"].as_array().unwrap().len(),
        ferkit_core::FULL_TOOL_COUNT + 5
    );

    // 7. POST /mcp tools/call -> 200 OK
    let call_body = json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "ferkit_json_format",
            "arguments": { "input": "{\"b\":1,\"a\":2}", "sort_keys": true }
        }
    })
    .to_string();
    let call_req = format!(
        "POST /mcp HTTP/1.1\r\nHost: {addr}\r\nMcp-Session-Id: {session_id}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        call_body.len(),
        call_body
    );
    let (code, _, body) = send_raw_http(addr, &call_req);
    assert_eq!(code, 200);
    let call_json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(call_json["result"]["isError"], false);
    assert_eq!(call_json["result"]["structuredContent"]["result"]["a"], 2);

    // 8. DELETE /mcp -> 204 No Content, then session is gone -> 404 Not Found
    let del_req =
        format!("DELETE /mcp HTTP/1.1\r\nHost: {addr}\r\nMcp-Session-Id: {session_id}\r\n\r\n");
    let (code, _, _) = send_raw_http(addr, &del_req);
    assert_eq!(code, 204);

    let (code, _, _) = send_raw_http(addr, &list_req);
    assert_eq!(code, 404);

    // Cleanly stop server thread
    shutdown.store(true, Ordering::SeqCst);
    let _ = TcpStream::connect(addr);
    server_thread
        .join()
        .expect("HTTP server thread exits cleanly");
}

#[test]
fn airlock_seal_and_apply_end_to_end_zero_leak_and_write_guard() {
    let reg = ToolRegistry::with_builtin_tools();
    let vault_dir = tempfile::tempdir().expect("create airlock dir");
    let read_dir = tempfile::tempdir().expect("create read dir");
    let write_dir = tempfile::tempdir().expect("create write dir");

    std::env::set_var("FERKIT_AIRLOCK_DIR", vault_dir.path());

    let stripe_secret = concat!("sk_", "live_", "51H9xK2L8mN4pQ7rS0tU3vW6yZ");
    let dotenv_secret = concat!("tok_", "synth_", "9876543210abcdef");
    let env_path = read_dir.path().join(".env");
    let original_env = format!(
        "APP_MODE=development\nSTRIPE_KEY={stripe_secret}\nCUSTOM_API_TOKEN={dotenv_secret}\nPORT=3000\n"
    );
    fs::write(&env_path, &original_env).unwrap();

    let config = McpServerConfig {
        mode: McpMode::Router,
        allow_dirs: vec![read_dir.path().to_path_buf()],
        allow_write_dirs: vec![write_dir.path().to_path_buf()],
        ..Default::default()
    };
    let sandbox = PathSandbox::from_dirs(&config.allow_dirs, &config.allow_write_dirs).unwrap();
    let mut session = McpSession::from_server_config(&config, sandbox);
    init_session(&mut session, &reg);

    // 1. Seal .env file via ferkit_airlock_seal (auto-enables include_dotenv_keys)
    let seal_resp = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_airlock_seal",
                    "arguments": {
                        "file_path": env_path.to_str().unwrap()
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(seal_resp["result"]["isError"], false);
    let seal_json_str = serde_json::to_string(&seal_resp).unwrap();
    assert!(!seal_json_str.contains(stripe_secret));
    assert!(!seal_json_str.contains(dotenv_secret));

    let seal_res = &seal_resp["result"]["structuredContent"]["result"];
    let session_id = seal_res["session_id"].as_str().unwrap().to_owned();
    assert!(session_id.starts_with("al_"));
    let sealed_text = seal_res["sealed_text"].as_str().unwrap().to_owned();
    assert!(sealed_text.contains("__FK_STRIPE_01__"));
    assert!(sealed_text.contains("__FK_ENV_01__"));
    assert_eq!(seal_res["total_replacements"], 2);
    assert_eq!(seal_res["unique_secrets"], 2);

    // Verify encrypted vault on disk does not contain raw secrets & has strict unix perms
    let vault_file = vault_dir.path().join(format!("{session_id}.vault"));
    let key_file = vault_dir.path().join(format!("{session_id}.key"));
    assert!(key_file.is_file());
    let vault_raw = fs::read_to_string(&vault_file).unwrap();
    assert!(!vault_raw.contains(stripe_secret));
    assert!(!vault_raw.contains(dotenv_secret));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&vault_file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(&key_file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    // 2. Sealing another snippet with the same session_id reuses deterministic tokens
    let second_seal = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_airlock_seal",
                    "arguments": {
                        "session_id": session_id,
                        "input": format!("backup_key={stripe_secret}")
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(second_seal["result"]["isError"], false);
    assert_eq!(
        second_seal["result"]["structuredContent"]["result"]["sealed_text"],
        "backup_key=__FK_STRIPE_01__"
    );

    // 3. Agent edits a non-secret line and applies back to sandboxed output_path
    let edited_sealed = format!(
        "# edited by agent\n{}",
        sealed_text.replace("APP_MODE=development", "APP_MODE=production")
    );
    let out_env = write_dir.path().join(".env.updated");
    let apply_resp = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_airlock_apply",
                    "arguments": {
                        "session_id": session_id,
                        "input": edited_sealed,
                        "output_path": out_env.to_str().unwrap()
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(apply_resp["result"]["isError"], false);

    // CRITICAL: MCP response must contain restored_count and ZERO raw secrets
    let apply_json_str = serde_json::to_string(&apply_resp).unwrap();
    assert!(!apply_json_str.contains(stripe_secret));
    assert!(!apply_json_str.contains(dotenv_secret));
    let apply_res = &apply_resp["result"]["structuredContent"]["result"];
    assert_eq!(apply_res["restored_count"], 2);
    assert_eq!(apply_res["unresolved_tokens"], json!([]));

    // Disk file must contain EXACT restored secrets + Agent's edit
    let written = fs::read_to_string(&out_env).unwrap();
    assert!(written.contains("# edited by agent"));
    assert!(written.contains("APP_MODE=production"));
    assert!(written.contains(&format!("STRIPE_KEY={stripe_secret}")));
    assert!(written.contains(&format!("CUSTOM_API_TOKEN={dotenv_secret}")));
    assert!(!written.contains("__FK_"));

    // 4. ferkit_airlock_apply must be rejected when --allow-write-dir is disabled
    let mut ro_session = McpSession::with_config(None, McpMode::Router);
    init_session(&mut ro_session, &reg);
    let rejected = ro_session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_airlock_apply",
                    "arguments": {
                        "session_id": session_id,
                        "input": edited_sealed,
                        "output_path": out_env.to_str().unwrap()
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(rejected["error"]["code"], -32602);
    assert!(rejected["error"]["message"]
        .as_str()
        .unwrap()
        .contains("--allow-write-dir"));

    std::env::remove_var("FERKIT_AIRLOCK_DIR");
}

#[test]
fn recipe_v2_metadata_and_openapi_breaking_gate_assertions() {
    let reg = ToolRegistry::with_builtin_tools();
    let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let config = McpServerConfig {
        mode: McpMode::Router,
        recipes_dir: Some(repo_root),
        ..Default::default()
    };
    let mut session = McpSession::from_server_config(&config, PathSandbox::default());
    init_session(&mut session, &reg);

    // 1. ferkit_list_recipes exposes rich Recipe v2 metadata
    let list_recipes = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "ferkit_list_recipes", "arguments": {} }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(list_recipes["result"]["isError"], false);
    let recipes = list_recipes["result"]["structuredContent"]["result"]
        .as_array()
        .unwrap();
    let gate_recipe = recipes
        .iter()
        .find(|r| r["name"] == "openapi-breaking-gate")
        .expect("openapi-breaking-gate recipe discovered");
    assert!(gate_recipe["description"]
        .as_str()
        .unwrap()
        .contains("OpenAPI"));
    assert!(gate_recipe["when_to_use"].as_str().unwrap().contains("CI"));
    assert_eq!(gate_recipe["inputs"]["kind"], "two-pane");
    assert_eq!(gate_recipe["assertions"].as_array().unwrap().len(), 1);
    assert_eq!(gate_recipe["assertions"][0]["name"], "no-breaking-changes");

    // 2. prompts/list & prompts/get include description, when_to_use, inputs, and assertions
    let prompts_list = session
        .handle_message(
            &json!({ "jsonrpc": "2.0", "id": 2, "method": "prompts/list" }),
            &reg,
        )
        .unwrap();
    let gate_prompt = prompts_list["result"]["prompts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "openapi-breaking-gate")
        .unwrap();
    assert!(gate_prompt["description"]
        .as_str()
        .unwrap()
        .contains("OpenAPI"));

    let prompt_get = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "prompts/get",
                "params": { "name": "openapi-breaking-gate" }
            }),
            &reg,
        )
        .unwrap();
    let prompt_text = prompt_get["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap();
    assert!(prompt_text.contains("When to use:"));
    assert!(prompt_text.contains("two-pane"));
    assert!(prompt_text.contains("no-breaking-changes"));

    // 3. openapi-breaking-gate passes on additive change
    let base_spec = json!({
        "openapi": "3.0.3",
        "info": { "title": "Demo", "version": "1.0.0" },
        "paths": {
            "/users": {
                "get": { "responses": { "200": { "description": "OK" } } }
            }
        }
    })
    .to_string();
    let additive_spec = json!({
        "openapi": "3.0.3",
        "info": { "title": "Demo", "version": "1.1.0" },
        "paths": {
            "/users": {
                "get": { "responses": { "200": { "description": "OK" } } }
            },
            "/health": {
                "get": { "responses": { "200": { "description": "OK" } } }
            }
        }
    })
    .to_string();
    let breaking_spec = json!({
        "openapi": "3.0.3",
        "info": { "title": "Demo", "version": "2.0.0" },
        "paths": {
            "/health": {
                "get": { "responses": { "200": { "description": "OK" } } }
            }
        }
    })
    .to_string();

    let additive_resp = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_pipeline",
                    "arguments": {
                        "recipe_name": "openapi-breaking-gate",
                        "left": base_spec,
                        "right": additive_spec
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(additive_resp["result"]["isError"], false);
    assert_eq!(
        additive_resp["result"]["structuredContent"]["result"]["gate"]["passed"],
        true
    );

    // 4. openapi-breaking-gate fails gate cleanly (isError: false) on breaking change
    let breaking_resp = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_pipeline",
                    "arguments": {
                        "recipe_name": "openapi-breaking-gate",
                        "left": base_spec,
                        "right": breaking_spec
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(breaking_resp["result"]["isError"], false);
    assert_eq!(
        breaking_resp["result"]["structuredContent"]["result"]["gate"]["passed"],
        false
    );
    let breaking_text = breaking_resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert!(breaking_text.starts_with("[GATE FAILED]"));
    assert!(breaking_text.contains("no-breaking-changes"));

    // 5. Ad-hoc inline assertions on ferkit_pipeline
    let adhoc_resp = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_pipeline",
                    "arguments": {
                        "recipe": "json-format",
                        "input": "{\"total\":5}",
                        "assertions": ["min-total:.total >= 5", "exact-total:.total == 10"]
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(adhoc_resp["result"]["isError"], false);
    let adhoc_gate = &adhoc_resp["result"]["structuredContent"]["result"]["gate"];
    assert_eq!(adhoc_gate["passed"], false);
    assert_eq!(adhoc_gate["results"][0]["passed"], true);
    assert_eq!(adhoc_gate["results"][1]["passed"], false);
}
