//! End-to-end integration tests for the compiled `ferkit` CLI binary and stdio MCP server.

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{json, Value};

fn ferkit_bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ferkit"))
}

fn run_with_stdin_bytes(args: &[&str], stdin_bytes: &[u8]) -> std::process::Output {
    let mut child = ferkit_bin()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn ferkit");
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(stdin_bytes).expect("write stdin");
    }
    child.wait_with_output().expect("wait ferkit")
}

fn run_with_stdin(args: &[&str], stdin_data: &str) -> std::process::Output {
    run_with_stdin_bytes(args, stdin_data.as_bytes())
}

#[test]
fn cli_tools_list_describe_and_invalid_category() {
    // `--describe` global shortcut returns all descriptors as a JSON array
    let desc_all = ferkit_bin().arg("--describe").output().unwrap();
    assert!(desc_all.status.success());
    let all_json: Value = serde_json::from_slice(&desc_all.stdout).unwrap();
    assert_eq!(
        all_json.as_array().unwrap().len(),
        ferkit_core::FULL_TOOL_COUNT
    );

    // `tools list --category json-data --output json`
    let list_json = ferkit_bin()
        .args([
            "tools",
            "list",
            "--category",
            "json-data",
            "--output",
            "json",
        ])
        .output()
        .unwrap();
    assert!(list_json.status.success());
    let lv: Value = serde_json::from_slice(&list_json.stdout).unwrap();
    assert_eq!(lv.as_array().unwrap().len(), 19);

    // Invalid category must exit non-zero and name available slugs
    let bad_cat = ferkit_bin()
        .args(["tools", "list", "--category", "does-not-exist"])
        .output()
        .unwrap();
    assert!(!bad_cat.status.success());
    let stderr = String::from_utf8_lossy(&bad_cat.stderr);
    assert!(stderr.contains("json-data"));

    // `tools describe json-format`
    let desc_one = ferkit_bin()
        .args(["tools", "describe", "json-format"])
        .output()
        .unwrap();
    assert!(desc_one.status.success());
    let dv: Value = serde_json::from_slice(&desc_one.stdout).unwrap();
    assert_eq!(dv["id"], "json-format");
    assert_eq!(dv["accepts_empty_input"], false);

    // `tools describe id-gen` advertises `accepts_empty_input: true`
    let desc_gen = ferkit_bin()
        .args(["tools", "describe", "id-gen"])
        .output()
        .unwrap();
    assert!(desc_gen.status.success());
    let gv: Value = serde_json::from_slice(&desc_gen.stdout).unwrap();
    assert_eq!(gv["accepts_empty_input"], true);
}

#[test]
fn cli_run_supports_stdin_no_newline_files_pairs_empty_input_and_conflict_checks() {
    // Stdin + `-n` emits exact bytes with no trailing newline
    let b64 = run_with_stdin(&["run", "base64-encode", "-n"], "FerKit");
    assert!(b64.status.success());
    assert_eq!(b64.stdout, b"RmVyS2l0");

    // Inline input + options + `--output json`
    let fmt = ferkit_bin()
        .args([
            "run",
            "json-format",
            r#"{"b":1,"a":2}"#,
            "-o",
            "sort_keys=true",
            "--output",
            "json",
        ])
        .output()
        .unwrap();
    assert!(fmt.status.success());
    let fv: Value = serde_json::from_slice(&fmt.stdout).unwrap();
    assert_eq!(fv["ok"], true);
    assert_eq!(fv["tool"], "json-format");
    assert_eq!(fv["data"]["a"], 2);

    // Streaming `--file` input with `hash`
    let tmp = std::env::temp_dir().join(format!("ferkit-cli-test-{}.txt", std::process::id()));
    std::fs::write(&tmp, b"FerKit").unwrap();
    let hashed = ferkit_bin()
        .args([
            "run",
            "hash",
            "--file",
            tmp.to_str().unwrap(),
            "-o",
            "algorithm=sha256",
            "-n",
        ])
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&tmp);
    assert!(hashed.status.success());
    assert_eq!(hashed.stdout.len(), 64);

    // Empty-input tool (`id-gen`) works with closed stdin and no inline arg
    let id_gen = run_with_stdin(&["run", "id-gen", "-o", "kind=ulid", "-n"], "");
    assert!(id_gen.status.success());
    assert_eq!(id_gen.stdout.len(), 26);

    // Two-pane `text-diff` with inline `--right`
    let diff = ferkit_bin()
        .args([
            "run",
            "text-diff",
            "line1\nline2\n",
            "--right",
            "line1\nline2-edited\n",
            "--output",
            "json",
        ])
        .output()
        .unwrap();
    assert!(diff.status.success());
    let dv: Value = serde_json::from_slice(&diff.stdout).unwrap();
    assert_eq!(dv["ok"], true);
    assert_eq!(dv["data"]["additions"], 1);
    assert_eq!(dv["data"]["removals"], 1);

    // Two-pane `json-diff` with inline `--right`
    let jdiff = ferkit_bin()
        .args([
            "run",
            "json-diff",
            r#"{"a":1,"b":2}"#,
            "--right",
            r#"{"a":1,"b":3,"c":4}"#,
            "-o",
            "format=json-patch",
        ])
        .output()
        .unwrap();
    assert!(jdiff.status.success());
    let jpatch: Value = serde_json::from_slice(&jdiff.stdout).unwrap();
    assert_eq!(jpatch.as_array().unwrap().len(), 2);

    // Two-pane `list-compare` with inline `--right`
    let lcmp = ferkit_bin()
        .args([
            "run",
            "list-compare",
            "alpha\nbeta\n",
            "--right",
            "beta\ngamma\n",
            "-o",
            "operation=intersection",
            "-n",
        ])
        .output()
        .unwrap();
    assert!(lcmp.status.success());
    assert_eq!(String::from_utf8_lossy(&lcmp.stdout), "beta");

    // Conflicting inline input + `--file` must be rejected by clap
    let conflict = ferkit_bin()
        .args(["run", "hash", "inline", "--file", "/tmp/does-not-matter"])
        .output()
        .unwrap();
    assert!(!conflict.status.success());
}

#[test]
fn cli_pipe_detect_and_completions_work_end_to_end() {
    // Multi-step pipeline with per-step options & JSON trace output
    let piped = ferkit_bin()
        .args([
            "pipe",
            "url-decode | base64-decode | json-format indent=2 sort_keys=true",
            "eyJiIjoxLCJhIjoyfQ%3D%3D",
            "--output",
            "json",
        ])
        .output()
        .unwrap();
    assert!(piped.status.success());
    let pv: Value = serde_json::from_slice(&piped.stdout).unwrap();
    assert_eq!(pv["ok"], true);
    assert_eq!(pv["meta"]["steps"].as_array().unwrap().len(), 3);
    assert_eq!(pv["data"]["a"], 2);

    // Pipeline starting with an empty-input generator (`id-gen | hash`)
    let gen_pipe = run_with_stdin(
        &[
            "pipe",
            "id-gen kind=uuid-v7 count=1 | hash algorithm=sha256",
            "-n",
        ],
        "",
    );
    assert!(gen_pipe.status.success());
    assert_eq!(gen_pipe.stdout.len(), 64);

    // Smart detect & `--apply`
    let det = ferkit_bin()
        .args(["detect", r#"{"k":1}"#, "--output", "json"])
        .output()
        .unwrap();
    assert!(det.status.success());
    let dv: Value = serde_json::from_slice(&det.stdout).unwrap();
    assert_eq!(dv["ok"], true);
    assert_eq!(dv["data"][0]["tool_id"], "json-format");

    let applied = ferkit_bin()
        .args(["detect", r#"{"k":1}"#, "--apply"])
        .output()
        .unwrap();
    assert!(applied.status.success());
    assert!(String::from_utf8_lossy(&applied.stdout).contains("\"k\": 1"));

    // Completions generation
    let comp = ferkit_bin().args(["completions", "zsh"]).output().unwrap();
    assert!(comp.status.success());
    assert!(String::from_utf8_lossy(&comp.stdout).contains("#compdef ferkit"));
}

#[test]
fn mcp_stdio_server_handles_full_jsonrpc_2_0_lifecycle_and_validation() {
    let requests = [
        // 1. initialize with 2025-06-18
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"} }
        })
        .to_string(),
        // 2. notification (no id -> must NOT emit response)
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        })
        .to_string(),
        // 3. ping
        json!({"jsonrpc": "2.0", "id": 2, "method": "ping"}).to_string(),
        // 4. tools/list (atomic tools + ferkit_pipeline + ferkit_detect)
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}).to_string(),
        // 5. valid tools/call (ferkit_json_format)
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "ferkit_json_format",
                "arguments": { "input": "{\"b\":1,\"a\":2}", "sort_keys": true }
            }
        })
        .to_string(),
        // 6. valid tools/call with omitted `input` on generator (`ferkit_id_gen`)
        json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "ferkit_id_gen",
                "arguments": { "kind": "ulid", "count": 1 }
            }
        })
        .to_string(),
        // 7. invalid option on tools/call -> must return -32602 Invalid Params
        json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "ferkit_json_format",
                "arguments": { "input": "{}", "unknown_opt": 123 }
            }
        })
        .to_string(),
        // 8. unknown method -> -32601
        json!({"jsonrpc": "2.0", "id": 7, "method": "no/such/method"}).to_string(),
        // 9. invalid jsonrpc version -> -32600
        json!({"jsonrpc": "1.0", "id": 8, "method": "ping"}).to_string(),
        // 10. malformed JSON -> -32700
        "{not valid json".to_owned(),
    ];

    let payload = format!("{}\n", requests.join("\n"));
    let out = run_with_stdin(&["mcp"], &payload);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let lines: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("valid JSON-RPC response line"))
        .collect();

    // 10 requests minus 1 notification = 9 responses
    assert_eq!(lines.len(), 9);

    // 1. initialize
    assert_eq!(lines[0]["id"], 1);
    assert_eq!(lines[0]["result"]["protocolVersion"], "2025-06-18");

    // 2. ping
    assert_eq!(lines[1]["id"], 2);
    assert!(lines[1]["result"].is_object());

    // 3. tools/list (atomic tools + ferkit_pipeline + ferkit_detect + ferkit_list_recipes + ferkit_airlock_seal + ferkit_airlock_apply)
    assert_eq!(lines[2]["id"], 3);
    let tools = lines[2]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), ferkit_core::FULL_TOOL_COUNT + 5);
    let id_gen = tools.iter().find(|t| t["name"] == "ferkit_id_gen").unwrap();
    assert_eq!(id_gen["inputSchema"]["additionalProperties"], false);
    assert!(id_gen["inputSchema"]["required"]
        .as_array()
        .is_none_or(Vec::is_empty));
    for two_pane_name in [
        "ferkit_text_diff",
        "ferkit_json_diff",
        "ferkit_list_compare",
        "ferkit_json_schema_validate",
    ] {
        let t = tools
            .iter()
            .find(|t| t["name"] == two_pane_name)
            .unwrap_or_else(|| panic!("missing MCP tool {two_pane_name}"));
        assert_eq!(t["inputSchema"]["required"], json!(["left", "right"]));
    }

    // 4. tools/call json-format
    assert_eq!(lines[3]["id"], 4);
    assert_eq!(lines[3]["result"]["isError"], false);
    let fmt_text = lines[3]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(fmt_text.find("\"a\"").unwrap() < fmt_text.find("\"b\"").unwrap());

    // 5. tools/call id-gen without input
    assert_eq!(lines[4]["id"], 5);
    assert_eq!(lines[4]["result"]["isError"], false);
    assert_eq!(
        lines[4]["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .len(),
        26
    );

    // 6. unknown option -> -32602
    assert_eq!(lines[5]["id"], 6);
    assert_eq!(lines[5]["error"]["code"], -32602);

    // 7. unknown method -> -32601
    assert_eq!(lines[6]["id"], 7);
    assert_eq!(lines[6]["error"]["code"], -32601);

    // 8. invalid jsonrpc version -> -32600
    assert_eq!(lines[7]["id"], 8);
    assert_eq!(lines[7]["error"]["code"], -32600);

    // 9. parse error -> -32700
    assert_eq!(lines[8]["error"]["code"], -32700);
}

#[test]
fn mcp_stdio_server_category_filtering_scopes_tools_and_rejects_invalid_slugs() {
    // Invalid category slug must fail fast with non-zero exit status
    let bad = ferkit_bin()
        .args(["mcp", "--categories", "not-a-category"])
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("json-data"));

    // Scoped MCP server exposes only `json-data` + `time-schedule` + 2 meta tools
    let requests = [
        json!({
            "jsonrpc": "2.0",
            "id": 0,
            "method": "initialize",
            "params": { "protocolVersion": "2025-06-18" }
        })
        .to_string(),
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}).to_string(),
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "ferkit_json_diff",
                "arguments": { "left": "{\"a\":1}", "right": "{\"a\":2}", "format": "json-patch" }
            }
        })
        .to_string(),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "ferkit_hash",
                "arguments": { "input": "blocked-by-scope" }
            }
        })
        .to_string(),
        // Pipeline attempting to invoke disallowed crypto-auth tool (`hash` or `aes-gcm`) must fail
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "ferkit_pipeline",
                "arguments": { "recipe": "json-format | hash", "input": "{\"a\":1}" }
            }
        })
        .to_string(),
        // Smart detect must filter out candidates from disallowed categories (e.g. JWT is crypto-auth)
        json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "ferkit_detect",
                "arguments": {
                    "input": "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.signature"
                }
            }
        })
        .to_string(),
    ];

    let payload = format!("{}\n", requests.join("\n"));
    let out = run_with_stdin(
        &["mcp", "--categories", "json-data,time-schedule"],
        &payload,
    );
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let lines: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 6);

    // 0. initialize
    assert_eq!(lines[0]["result"]["protocolVersion"], "2025-06-18");

    // 1. tools/list: json-data + time-schedule + 3 meta
    let tools = lines[1]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 27);
    assert!(tools.iter().any(|t| t["name"] == "ferkit_json_diff"));
    assert!(!tools.iter().any(|t| t["name"] == "ferkit_hash"));

    // 2. in-scope two-pane json-diff call succeeds
    assert_eq!(lines[2]["result"]["isError"], false);
    assert!(lines[2]["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("replace"));

    // 3. out-of-scope ferkit_hash call is rejected with -32602
    assert_eq!(lines[3]["error"]["code"], -32602);

    // 4. out-of-scope step inside ferkit_pipeline is rejected with -32602
    assert_eq!(lines[4]["error"]["code"], -32602);
    assert!(lines[4]["error"]["message"]
        .as_str()
        .unwrap()
        .contains("disallowed by --categories policy"));

    // 5. ferkit_detect never recommends tools outside allowed categories
    assert_eq!(lines[5]["result"]["isError"], false);
    let detected = lines[5]["result"]["structuredContent"]["result"]
        .as_array()
        .unwrap();
    assert!(detected
        .iter()
        .all(|m| { matches!(m["category"].as_str(), Some("json_data" | "time_schedule")) }));
}

#[test]
fn mcp_stdio_enforces_init_protocol_version_gating_and_image_content() {
    // 1. Uninitialized call returns -32002; 2024-11-05 omits structuredContent & annotations
    let reqs_v1 = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}).to_string(),
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "initialize",
            "params": { "protocolVersion": "2024-11-05" }
        })
        .to_string(),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "ferkit_qr_generate",
                "arguments": { "input": "https://ferkit.dev", "render": "png-data-uri" }
            }
        })
        .to_string(),
    ];
    let out = run_with_stdin(&["mcp"], &format!("{}\n", reqs_v1.join("\n")));
    assert!(out.status.success());
    let lines: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0]["error"]["code"], -32002);
    assert_eq!(lines[1]["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(lines[2]["result"]["isError"], false);
    assert!(lines[2]["result"].get("structuredContent").is_none());
    assert_eq!(lines[2]["result"]["content"][0]["type"], "image");
    assert_eq!(lines[2]["result"]["content"][0]["mimeType"], "image/png");
}

#[test]
fn cli_binary_output_supports_out_file_and_raw_binary_stdout() {
    let tmp_png = std::env::temp_dir().join(format!("ferkit-cli-qr-{}.png", std::process::id()));
    let _ = std::fs::remove_file(&tmp_png);

    let file_out = ferkit_bin()
        .args([
            "run",
            "qr-generate",
            "https://ferkit.dev",
            "-o",
            "render=png-data-uri",
            "--out",
            tmp_png.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        file_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&file_out.stderr)
    );
    let png_bytes = std::fs::read(&tmp_png).expect("PNG file should exist");
    assert!(
        png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "expected PNG magic header, got {:?}",
        &png_bytes[..png_bytes.len().min(8)]
    );
    let _ = std::fs::remove_file(&tmp_png);

    let raw_out = ferkit_bin()
        .args([
            "run",
            "qr-generate",
            "https://ferkit.dev",
            "-o",
            "render=png-data-uri",
            "--raw-binary",
        ])
        .output()
        .unwrap();
    assert!(raw_out.status.success());
    assert!(raw_out.stdout.starts_with(b"\x89PNG\r\n\x1a\n"));

    // Raw binary PNG bytes piped directly into `qr-decode` via stdin (non-UTF-8).
    let decoded = run_with_stdin_bytes(&["run", "qr-decode"], &raw_out.stdout);
    assert!(
        decoded.status.success(),
        "qr-decode stderr: {}",
        String::from_utf8_lossy(&decoded.stderr)
    );
    assert!(
        String::from_utf8_lossy(&decoded.stdout).contains("https://ferkit.dev"),
        "expected decoded QR payload, got: {}",
        String::from_utf8_lossy(&decoded.stdout)
    );

    // Arbitrary non-UTF-8 binary bytes piped directly into `hash`.
    let bin_hash = run_with_stdin_bytes(
        &["run", "hash", "-o", "algorithm=sha256"],
        &[0xff, 0x00, 0xfe, 0x01],
    );
    assert!(
        bin_hash.status.success(),
        "hash stderr: {}",
        String::from_utf8_lossy(&bin_hash.stderr)
    );
    assert!(!bin_hash.stdout.is_empty());
}

#[test]
fn cli_rejects_unsupported_output_flags_and_prints_mcp_config() {
    let bad_tools = ferkit_bin()
        .args(["--out", "ignored.txt", "tools", "list"])
        .output()
        .unwrap();
    assert!(!bad_tools.status.success());

    let bad_detect = ferkit_bin()
        .args(["--raw-binary", "detect", "{\"a\":1}"])
        .output()
        .unwrap();
    assert!(!bad_detect.status.success());

    let bad_combo = ferkit_bin()
        .args([
            "--output",
            "json",
            "--raw-binary",
            "run",
            "base64-encode",
            "hi",
        ])
        .output()
        .unwrap();
    assert!(!bad_combo.status.success());

    let cfg_claude = ferkit_bin()
        .args([
            "mcp",
            "print-config",
            "--client",
            "claude-code",
            "--categories",
            "json-data,codec",
        ])
        .output()
        .unwrap();
    assert!(cfg_claude.status.success());
    let claude_text = String::from_utf8(cfg_claude.stdout).unwrap();
    assert!(claude_text.contains("claude mcp add ferkit"));
    assert!(claude_text.contains("--categories json-data,codec"));

    let cfg_cursor = ferkit_bin()
        .args(["mcp", "print-config", "--client", "cursor"])
        .output()
        .unwrap();
    assert!(cfg_cursor.status.success());
    let cursor_json: Value = serde_json::from_slice(&cfg_cursor.stdout).unwrap();
    assert_eq!(cursor_json["mcpServers"]["ferkit"]["args"], json!(["mcp"]));
}

#[test]
fn mcp_deduplicates_image_structured_content_and_honors_cancellation() {
    // 1) In MCP 2025-06-18, ImageContent must NOT duplicate base64 inside structuredContent.
    // 2) `notifications/cancelled` arriving on stdin while an earlier worker job runs cancels
    //    the targeted queued request cleanly before execution.
    let reqs = [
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
                "name": "ferkit_qr_generate",
                "arguments": { "input": "https://ferkit.dev", "render": "png-data-uri" }
            }
        })
        .to_string(),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "ferkit_kdf_derive",
                "arguments": {
                    "input": "password",
                    "algorithm": "pbkdf2-sha256",
                    "salt": "0102030405060708",
                    "iterations": 80000
                }
            }
        })
        .to_string(),
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "ferkit_pipeline",
                "arguments": {
                    "recipe": "base64-encode | hash",
                    "input": "hello cancel"
                }
            }
        })
        .to_string(),
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/cancelled",
            "params": { "requestId": 4, "reason": "client aborted" }
        })
        .to_string(),
    ];

    let out = run_with_stdin(&["mcp"], &format!("{}\n", reqs.join("\n")));
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 4);

    // id=2: QR PNG image content without duplicate base64 in structuredContent
    assert_eq!(lines[1]["id"], 2);
    assert_eq!(lines[1]["result"]["content"][0]["type"], "image");
    assert_eq!(lines[1]["result"]["content"][0]["mimeType"], "image/png");
    let structured_str = serde_json::to_string(&lines[1]["result"]["structuredContent"]).unwrap();
    assert!(
        !structured_str.contains("data:image/"),
        "structuredContent must not duplicate inline data URI: {structured_str}"
    );
    assert_eq!(
        lines[1]["result"]["structuredContent"]["result"]["content_encoding"],
        "mcp_image_content"
    );

    // id=3: PBKDF2 succeeded
    assert_eq!(lines[2]["id"], 3);
    assert_eq!(lines[2]["result"]["isError"], false);

    // id=4: cancelled while id=3 was executing on the worker thread
    assert_eq!(lines[3]["id"], 4);
    assert_eq!(lines[3]["result"]["isError"], true);
    let err_text = lines[3]["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or("");
    assert!(
        err_text.to_ascii_lowercase().contains("cancel"),
        "expected cancellation error for id=4, got: {err_text}"
    );
}

#[test]
fn closed_pipe_and_chunked_stdin_are_handled_cleanly() {
    let mut child = ferkit_bin()
        .arg("--describe")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let result = child.wait_with_output().unwrap();
    assert!(
        result.status.success(),
        "{:?}",
        String::from_utf8_lossy(&result.stderr)
    );
    let payload = vec![0xff; 131075];
    use base64::Engine;
    let result = run_with_stdin_bytes(&["-n", "run", "base64-encode"], &payload);
    assert!(result.status.success());
    assert_eq!(
        result.stdout,
        base64::engine::general_purpose::STANDARD
            .encode(&payload)
            .as_bytes()
    );
}

#[test]
fn codex_config_and_concurrent_mcp_keep_request_ids() {
    let config = ferkit_bin()
        .args([
            "mcp",
            "print-config",
            "--client",
            "codex",
            "-c",
            "json-data",
        ])
        .output()
        .unwrap();
    let config = String::from_utf8(config.stdout).unwrap();
    assert!(config.starts_with("[mcp_servers.ferkit]"));
    assert!(config.contains(r#"args = ["mcp","--categories","json-data"]"#));
    let mut requests=vec![json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}).to_string()];
    for id in 1..=12 {
        requests.push(json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"ferkit_json_format","arguments":{"input":id.to_string()}}}).to_string());
    }
    let result = run_with_stdin(&["mcp", "--jobs", "3"], &requests.join("\n"));
    assert!(result.status.success());
    let mut ids = std::collections::HashSet::new();
    for line in String::from_utf8(result.stdout).unwrap().lines() {
        let value: Value = serde_json::from_str(line).unwrap();
        let id = value["id"].as_u64().unwrap();
        assert!(ids.insert(id));
        if id != 0 {
            assert_eq!(value["result"]["content"][0]["text"], id.to_string());
        }
    }
    assert_eq!(ids.len(), 13);
}

#[test]
fn mcp_router_mode_and_profile_isolation_work_end_to_end() {
    // Conflicting --profile and --categories must be rejected
    let conflict = ferkit_bin()
        .args(["mcp", "--profile", "minimal", "--categories", "json-data"])
        .output()
        .unwrap();
    assert!(!conflict.status.success());

    // `print-config --client cursor --mode router --profile web` emits exact args
    let cfg_cursor = ferkit_bin()
        .args([
            "mcp",
            "print-config",
            "--client",
            "cursor",
            "--mode",
            "router",
            "--profile",
            "web",
        ])
        .output()
        .unwrap();
    assert!(
        cfg_cursor.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&cfg_cursor.stderr)
    );
    let cursor_json: Value = serde_json::from_slice(&cfg_cursor.stdout).unwrap();
    assert_eq!(
        cursor_json["mcpServers"]["ferkit"]["args"],
        json!(["mcp", "--mode", "router", "--profile", "web"])
    );

    // Router mode with `--profile minimal` (json-data + codec only)
    let requests = [
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2025-06-18" }
        })
        .to_string(),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }).to_string(),
        // Search for json tools within minimal profile
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "ferkit_search_tools",
                "arguments": { "query": "json", "limit": 10 }
            }
        })
        .to_string(),
        // Search for out-of-profile crypto tool (`hash`) must return no crypto-auth tools
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "ferkit_search_tools",
                "arguments": { "query": "hash", "category": "crypto-auth" }
            }
        })
        .to_string(),
        // Describe an allowed tool (`json-format`)
        json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "ferkit_describe_tool",
                "arguments": { "tool": "json-format" }
            }
        })
        .to_string(),
        // Describe a disallowed tool (`hash`, crypto-auth) -> -32602
        json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "ferkit_describe_tool",
                "arguments": { "tool": "hash" }
            }
        })
        .to_string(),
        // Execute an allowed tool via `ferkit_run`
        json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": {
                "name": "ferkit_run",
                "arguments": {
                    "tool": "json-format",
                    "input": "{\"b\":1,\"a\":2}",
                    "options": { "sort_keys": true, "indent": 2 }
                }
            }
        })
        .to_string(),
        // Execute a disallowed tool via `ferkit_run` -> -32602
        json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "tools/call",
            "params": {
                "name": "ferkit_run",
                "arguments": {
                    "tool": "hash",
                    "input": "blocked"
                }
            }
        })
        .to_string(),
    ];

    let out = run_with_stdin(
        &["mcp", "--mode", "router", "--profile", "minimal"],
        &format!("{}\n", requests.join("\n")),
    );
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 8);

    // tools/list returns ONLY 8 compact meta-tools
    let tools = lines[1]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 8);
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        vec![
            "ferkit_search_tools",
            "ferkit_describe_tool",
            "ferkit_run",
            "ferkit_pipeline",
            "ferkit_detect",
            "ferkit_list_recipes",
            "ferkit_airlock_seal",
            "ferkit_airlock_apply",
        ]
    );

    // Search results only contain minimal profile categories (`json-data` or `codec`)
    let search_hits = lines[2]["result"]["structuredContent"]["result"]
        .as_array()
        .unwrap();
    assert!(!search_hits.is_empty());
    assert!(search_hits.iter().any(|t| t["id"] == "json-format"));
    assert!(search_hits
        .iter()
        .all(|t| matches!(t["category"].as_str(), Some("json-data" | "codec"))));

    // Out-of-profile search returns empty
    let empty_hits = lines[3]["result"]["structuredContent"]["result"]
        .as_array()
        .unwrap();
    assert!(empty_hits.is_empty());

    // Describe allowed tool returns full schema
    let described = &lines[4]["result"]["structuredContent"]["result"];
    assert_eq!(described["id"], "json-format");
    assert_eq!(described["is_two_pane"], false);
    assert_eq!(described["accepts_empty_input"], false);
    assert!(described["inputSchema"]["properties"]["sort_keys"].is_object());

    // Describe disallowed tool fails with -32602
    assert_eq!(lines[5]["error"]["code"], -32602);

    // Run allowed tool succeeds with sorted JSON
    assert_eq!(lines[6]["result"]["isError"], false);
    let fmt_text = lines[6]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(fmt_text.find("\"a\"").unwrap() < fmt_text.find("\"b\"").unwrap());

    // Run disallowed tool fails with -32602
    assert_eq!(lines[7]["error"]["code"], -32602);
}

#[test]
fn mcp_router_directory_tools_describe_and_run_end_to_end() {
    let dup_manifest = json!({
        "entries": [
            {
                "path": "a.txt",
                "kind": "file",
                "data": "data:text/plain;base64,SGVsbG8gRmVyS2l0"
            },
            {
                "path": "sub/b.txt",
                "kind": "file",
                "data": "data:text/plain;base64,SGVsbG8gRmVyS2l0"
            },
            {
                "path": "other.txt",
                "kind": "file",
                "data": "data:text/plain;base64,ZGlmZmVyZW50"
            }
        ]
    })
    .to_string();

    let left_manifest = json!({
        "entries": [
            {
                "path": "a.txt",
                "kind": "file",
                "data": "data:text/plain;base64,SGVsbG8="
            },
            {
                "path": "removed.txt",
                "kind": "file",
                "data": "data:text/plain;base64,Qnll"
            }
        ]
    })
    .to_string();

    let right_manifest = json!({
        "entries": [
            {
                "path": "a.txt",
                "kind": "file",
                "data": "data:text/plain;base64,SGVsbG8h"
            },
            {
                "path": "added.txt",
                "kind": "file",
                "data": "data:text/plain;base64,TmV3"
            }
        ]
    })
    .to_string();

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
                "name": "ferkit_describe_tool",
                "arguments": { "tool": "duplicate-files" }
            }
        })
        .to_string(),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "ferkit_describe_tool",
                "arguments": { "tool": "directory-diff" }
            }
        })
        .to_string(),
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "ferkit_run",
                "arguments": {
                    "tool": "duplicate-files",
                    "input": dup_manifest
                }
            }
        })
        .to_string(),
        json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "ferkit_run",
                "arguments": {
                    "tool": "directory-diff",
                    "left": left_manifest,
                    "right": right_manifest
                }
            }
        })
        .to_string(),
    ];

    let out = run_with_stdin(
        &["mcp", "--mode", "router"],
        &format!("{}\n", requests.join("\n")),
    );
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let lines: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 5);

    // 2. duplicate-files schema check
    assert_eq!(lines[1]["result"]["isError"], false);
    let dup_input_desc = lines[1]["result"]["structuredContent"]["result"]["inputSchema"]
        ["properties"]["input"]["description"]
        .as_str()
        .unwrap();
    assert!(dup_input_desc.contains("entries"));
    assert!(dup_input_desc.contains("data"));
    assert!(!dup_input_desc.contains("content"));
    assert!(!dup_input_desc.contains("directory path"));

    // 3. directory-diff schema check
    assert_eq!(lines[2]["result"]["isError"], false);
    let diff_props =
        &lines[2]["result"]["structuredContent"]["result"]["inputSchema"]["properties"];
    for side in ["left", "right"] {
        let desc = diff_props[side]["description"].as_str().unwrap();
        assert!(desc.contains("entries"));
        assert!(desc.contains("data"));
        assert!(!desc.contains("content"));
        assert!(!desc.contains("directory path"));
    }

    // 4. duplicate-files router execution
    assert_eq!(lines[3]["result"]["isError"], false);
    let dup_res = &lines[3]["result"]["structuredContent"]["result"];
    assert_eq!(dup_res["group_count"], 1);
    assert_eq!(dup_res["reclaimable_bytes"], 12);
    assert_eq!(dup_res["groups"][0]["files"], json!(["a.txt", "sub/b.txt"]));

    // 5. directory-diff router execution
    assert_eq!(lines[4]["result"]["isError"], false);
    let diff_res = &lines[4]["result"]["structuredContent"]["result"];
    assert_eq!(diff_res["change_count"], 3);
    assert_eq!(
        diff_res["changes"],
        json!([
            { "path": "a.txt", "change": "modified" },
            { "path": "added.txt", "change": "added" },
            { "path": "removed.txt", "change": "removed" }
        ])
    );
}

#[test]
fn mcp_docx_markdown_returns_embedded_resource() {
    use base64::Engine as _;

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
                "name": "ferkit_docx_markdown",
                "arguments": {
                    "input": "# FerKit\n\nHello **DOCX**!",
                    "direction": "markdown-to-docx"
                }
            }
        })
        .to_string(),
    ];

    let out = run_with_stdin(&["mcp"], &format!("{}\n", requests.join("\n")));
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let lines: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);

    let res = &lines[1]["result"];
    assert_eq!(res["isError"], false);
    let content = res["content"].as_array().unwrap();
    assert!(content.len() >= 2);
    assert_eq!(content[0]["type"], "resource");
    assert_eq!(
        content[0]["resource"]["mimeType"],
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
    );
    let uri = content[0]["resource"]["uri"].as_str().unwrap();
    assert!(
        uri.ends_with(".docx"),
        "expected .docx resource URI, got: {uri}"
    );
    let blob = content[0]["resource"]["blob"].as_str().unwrap();
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(blob)
        .expect("valid base64 DOCX blob");
    assert!(
        decoded.starts_with(b"PK"),
        "expected ZIP/DOCX magic header PK, got {:?}",
        &decoded[..decoded.len().min(4)]
    );
    assert_eq!(content[1]["type"], "text");
    assert!(!content[1]["text"].as_str().unwrap().is_empty());
}

#[test]
fn cli_recipes_list_and_run_end_to_end() {
    let tmp_root =
        std::env::temp_dir().join(format!("ferkit-cli-recipes-test-{}", std::process::id()));
    let recipes_dir = tmp_root.join(".ferkit").join("recipes");
    let _ = std::fs::remove_dir_all(&tmp_root);
    std::fs::create_dir_all(&recipes_dir).expect("create .ferkit/recipes dir");

    let recipe_path = recipes_dir.join("clean-json.json");
    std::fs::write(
        &recipe_path,
        json!({
            "name": "clean-json",
            "steps": ["json-format"],
            "step_args": ["sort_keys=true indent=2"]
        })
        .to_string(),
    )
    .expect("write clean-json.json");

    let dir_arg = tmp_root.to_str().unwrap();

    // 1. `ferkit recipes list --dir <tmp> --output json`
    let list_out = ferkit_bin()
        .args(["recipes", "list", "--dir", dir_arg, "--output", "json"])
        .output()
        .unwrap();
    assert!(
        list_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&list_out.stderr)
    );
    let listed: Value = serde_json::from_slice(&list_out.stdout).unwrap();
    let arr = listed.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["name"], "clean-json");
    assert_eq!(arr[0]["steps"], json!(["json-format"]));
    assert!(arr[0]["path"]
        .as_str()
        .unwrap()
        .ends_with("clean-json.json"));
    assert!(arr[0]["recipe_expr"]
        .as_str()
        .unwrap()
        .contains("json-format"));

    // 2. `ferkit recipes run clean-json --dir <tmp> '{"b":1,"a":2}'`
    let run_out = ferkit_bin()
        .args([
            "recipes",
            "run",
            "clean-json",
            "--dir",
            dir_arg,
            r#"{"b":1,"a":2}"#,
        ])
        .output()
        .unwrap();
    assert!(
        run_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&run_out.stderr)
    );
    let rendered = String::from_utf8(run_out.stdout).unwrap();
    assert!(rendered.find("\"a\"").unwrap() < rendered.find("\"b\"").unwrap());

    // 3. `.json` suffix & case-insensitive lookup + `--output json`
    let run_json = ferkit_bin()
        .args([
            "recipes",
            "run",
            "CLEAN-JSON.json",
            "--dir",
            dir_arg,
            r#"{"b":1,"a":2}"#,
            "--output",
            "json",
        ])
        .output()
        .unwrap();
    assert!(
        run_json.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&run_json.stderr)
    );
    let rjv: Value = serde_json::from_slice(&run_json.stdout).unwrap();
    assert_eq!(rjv["ok"], true);
    assert_eq!(rjv["data"]["a"], 2);
    assert_eq!(rjv["meta"]["steps"].as_array().unwrap().len(), 1);

    // 4. Unknown recipe lists available recipe names in error output
    let missing = ferkit_bin()
        .args(["recipes", "run", "does-not-exist", "--dir", dir_arg, "{}"])
        .output()
        .unwrap();
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("clean-json"));

    let _ = std::fs::remove_dir_all(&tmp_root);
}
