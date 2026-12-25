use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use ferkit_core::ToolOutput;
use serde_json::json;

use super::io::tool_result_ok;
use super::session::{remove_in_flight, IncomingAction};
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
    assert_eq!(
        init_resp["result"]["capabilities"]["prompts"]["listChanged"],
        false
    );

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
    assert_eq!(tools.len(), ferkit_core::FULL_TOOL_COUNT + 5);
    assert!(tools.iter().any(|t| t["name"] == "ferkit_airlock_seal"));
    assert!(tools.iter().any(|t| t["name"] == "ferkit_airlock_apply"));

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
    // 5 TimeSchedule tools + ferkit_pipeline + ferkit_detect + ferkit_list_recipes
    assert_eq!(scoped_tools.len(), 8);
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

#[test]
fn mcp_rejects_duplicate_in_flight_request_id_and_enforces_6mib_limit() {
    let reg = ToolRegistry::with_builtin_tools();
    let mut session = McpSession::new();
    init_session(&mut session, &reg, "2025-06-18");

    let req = json!({
        "jsonrpc": "2.0",
        "id": 42,
        "method": "tools/call",
        "params": {
            "name": "ferkit_json_format",
            "arguments": { "input": "{}" }
        }
    });
    let first = session.classify_message(&req, &reg);
    let (req_key, req_seq) = match first {
        IncomingAction::ExecuteToolCall {
            req_key, req_seq, ..
        } => (req_key, req_seq),
        _ => panic!("expected ExecuteToolCall for first request"),
    };

    // Second request with the same in-flight ID must be rejected with -32600
    let dup = session.classify_message(&req, &reg);
    match dup {
        IncomingAction::Respond(resp) => {
            assert_eq!(resp["error"]["code"], -32600);
            assert!(resp["error"]["message"]
                .as_str()
                .unwrap()
                .contains("duplicate in-flight"));
        }
        _ => panic!("expected duplicate in-flight error response"),
    }

    // Removing with wrong sequence number does not clear the entry; right seq clears it
    remove_in_flight(&session.in_flight, &req_key, req_seq.wrapping_add(1));
    assert!(session.in_flight.lock().unwrap().contains_key(&req_key));
    remove_in_flight(&session.in_flight, &req_key, req_seq);
    assert!(!session.in_flight.lock().unwrap().contains_key(&req_key));

    // 6 MiB text output limit in tool_result_ok
    let oversized_text = ToolOutput::text("x".repeat(MAX_MCP_PAYLOAD_BYTES + 1));
    let over_resp = tool_result_ok(json!(1), &oversized_text, None, true);
    assert_eq!(over_resp["result"]["isError"], true);
    assert!(over_resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("6 MiB"));

    // Generalized non-image binary attachment (arbitrary MIME type) -> MCP EmbeddedResource
    let custom_bin =
        ToolOutput::text("summary").with_binary(b"hello-bin".to_vec(), "application/octet-stream");
    let bin_resp = tool_result_ok(json!(2), &custom_bin, None, false);
    assert_eq!(bin_resp["result"]["isError"], false);
    assert_eq!(bin_resp["result"]["content"][0]["type"], "resource");
    assert_eq!(
        bin_resp["result"]["content"][0]["resource"]["uri"],
        "ferkit://output/result.bin"
    );
    assert_eq!(
        bin_resp["result"]["content"][0]["resource"]["mimeType"],
        "application/octet-stream"
    );
    assert_eq!(
        bin_resp["result"]["content"][0]["resource"]["blob"],
        STANDARD.encode(b"hello-bin")
    );
    assert_eq!(bin_resp["result"]["content"][1]["type"], "text");
    assert_eq!(bin_resp["result"]["content"][1]["text"], "summary");

    // Empty summary text omits the trailing text item and maps known MIME extensions
    let pdf_bin = ToolOutput::text("").with_binary(b"%PDF-1.7".to_vec(), "application/pdf");
    let pdf_resp = tool_result_ok(json!(3), &pdf_bin, None, false);
    assert_eq!(pdf_resp["result"]["isError"], false);
    assert_eq!(pdf_resp["result"]["content"].as_array().unwrap().len(), 1);
    assert_eq!(
        pdf_resp["result"]["content"][0]["resource"]["uri"],
        "ferkit://output/result.pdf"
    );
}

#[test]
fn mcp_directory_tools_schema_and_router_execution() {
    let reg = ToolRegistry::with_builtin_tools();
    let mut session = McpSession::with_config(None, McpMode::Router);
    init_session(&mut session, &reg, "2025-06-18");

    // 1. Verify `duplicate-files` inputSchema description
    let dup_desc = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_describe_tool",
                    "arguments": { "tool": "duplicate-files" }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(dup_desc["result"]["isError"], false);
    let dup_input_desc = dup_desc["result"]["structuredContent"]["result"]["inputSchema"]
        ["properties"]["input"]["description"]
        .as_str()
        .unwrap();
    assert!(dup_input_desc.contains("entries"));
    assert!(dup_input_desc.contains("data"));
    assert!(!dup_input_desc.contains("content"));
    assert!(!dup_input_desc.contains("directory path"));

    // 2. Verify `directory-diff` left/right inputSchema descriptions
    let diff_desc = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_describe_tool",
                    "arguments": { "tool": "directory-diff" }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(diff_desc["result"]["isError"], false);
    let diff_props =
        &diff_desc["result"]["structuredContent"]["result"]["inputSchema"]["properties"];
    for side in ["left", "right"] {
        let desc = diff_props[side]["description"].as_str().unwrap();
        assert!(desc.contains("entries"));
        assert!(desc.contains("data"));
        assert!(!desc.contains("content"));
        assert!(!desc.contains("directory path"));
    }

    // 3. Execute `duplicate-files` via `ferkit_run` using the documented JSON manifest
    let dup_manifest = json!({
        "entries": [
            {
                "path": "a.txt",
                "kind": "file",
                "data": "data:text/plain;base64,SGVsbG8gRmVyS2l0"
            },
            {
                "path": "copy/b.txt",
                "kind": "file",
                "data": "data:text/plain;base64,SGVsbG8gRmVyS2l0"
            },
            {
                "path": "unique.txt",
                "kind": "file",
                "data": "data:text/plain;base64,ZGlmZmVyZW50"
            }
        ]
    })
    .to_string();
    let dup_run = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_run",
                    "arguments": {
                        "tool": "duplicate-files",
                        "input": dup_manifest
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(dup_run["result"]["isError"], false);
    let dup_res = &dup_run["result"]["structuredContent"]["result"];
    assert_eq!(dup_res["group_count"], 1);
    assert_eq!(dup_res["reclaimable_bytes"], 12);
    assert_eq!(
        dup_res["groups"][0]["files"],
        json!(["a.txt", "copy/b.txt"])
    );

    // 4. Execute `directory-diff` via `ferkit_run` using left/right JSON manifests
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
    let diff_run = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_run",
                    "arguments": {
                        "tool": "directory-diff",
                        "left": left_manifest,
                        "right": right_manifest
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(diff_run["result"]["isError"], false);
    let diff_res = &diff_run["result"]["structuredContent"]["result"];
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
fn mcp_airlock_validation_and_category_policy_guards() {
    let reg = ToolRegistry::with_builtin_tools();
    let mut session = McpSession::with_config(None, McpMode::Router);
    init_session(&mut session, &reg, "2025-06-18");

    // Router mode exposes 8 compact meta-tools including Airlock seal & apply
    let list_resp = session
        .handle_message(
            &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            &reg,
        )
        .unwrap();
    let tools = list_resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 8);
    assert!(tools.iter().any(|t| t["name"] == "ferkit_airlock_seal"));
    assert!(tools.iter().any(|t| t["name"] == "ferkit_airlock_apply"));

    // Reject invalid session_id with path traversal
    let bad_sid = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_airlock_seal",
                    "arguments": {
                        "input": "hello",
                        "session_id": "../escape"
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(bad_sid["error"]["code"], -32602);

    // Reject ferkit_airlock_apply when --allow-write-dir is disabled
    let no_write = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_airlock_apply",
                    "arguments": {
                        "session_id": "al_0123456789abcdef",
                        "input": "TOKEN=__FK_STRIPE_01__",
                        "output_path": "/tmp/out.env"
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(no_write["error"]["code"], -32602);
    assert!(no_write["error"]["message"]
        .as_str()
        .unwrap()
        .contains("--allow-write-dir"));

    // Category filter excluding CryptoAuth blocks airlock tools
    let mut scoped = McpSession::with_config(Some(vec![ToolCategory::JsonData]), McpMode::Router);
    init_session(&mut scoped, &reg, "2025-06-18");
    let blocked_seal = scoped
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_airlock_seal",
                    "arguments": { "input": "plain" }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(blocked_seal["error"]["code"], -32602);
}

#[test]
fn mcp_pipeline_adhoc_assertions_and_skip_flag() {
    let reg = ToolRegistry::with_builtin_tools();
    let mut session = McpSession::new();
    init_session(&mut session, &reg, "2025-06-18");

    // Passing ad-hoc assertion
    let pass_resp = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_pipeline",
                    "arguments": {
                        "recipe": "json-format",
                        "input": "{\"ok\":true,\"count\":2}",
                        "assertions": ["has-ok:.ok == true", ".count == 2"]
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(pass_resp["result"]["isError"], false);
    assert_eq!(
        pass_resp["result"]["structuredContent"]["result"]["gate"]["passed"],
        true
    );

    // Failing ad-hoc assertion keeps isError: false and prepends [GATE FAILED]
    let fail_resp = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_pipeline",
                    "arguments": {
                        "recipe": "json-format",
                        "input": "{\"ok\":false,\"count\":0}",
                        "assertions": ["must-be-ok:.ok == true"]
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(fail_resp["result"]["isError"], false);
    assert_eq!(
        fail_resp["result"]["structuredContent"]["result"]["gate"]["passed"],
        false
    );
    let fail_text = fail_resp["result"]["content"][0]["text"].as_str().unwrap();
    assert!(fail_text.starts_with("[GATE FAILED]"));
    assert!(fail_text.contains("must-be-ok"));

    // skip_assertions: true suppresses gate evaluation
    let skip_resp = session
        .handle_message(
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "ferkit_pipeline",
                    "arguments": {
                        "recipe": "json-format",
                        "input": "{\"ok\":false}",
                        "assertions": ["must-be-ok:.ok == true"],
                        "skip_assertions": true
                    }
                }
            }),
            &reg,
        )
        .unwrap();
    assert_eq!(skip_resp["result"]["isError"], false);
    assert!(skip_resp["result"]["structuredContent"]["result"]
        .get("gate")
        .is_none());
}
