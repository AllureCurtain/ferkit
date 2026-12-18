//! Zero-overhead Model Context Protocol (MCP) JSON-RPC 2.0 server over `stdio`.
//!
//! Exposes every atomic tool registered in `ferkit-core` (plus `ferkit_pipeline` and `ferkit_detect`)
//! to AI Coding Agents (Claude Code, Cursor, Codex, Windsurf, etc.) via `ferkit mcp`.

use std::io::{self, BufRead, Write};

use anyhow::Result;
use ferkit_core::{
    CancellationToken, Pipeline, SmartDetector, ToolCategory, ToolInput, ToolOptions, ToolRegistry,
};
use serde_json::{json, Map, Value};

/// MCP protocol revisions supported by this server (newest first).
const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";

/// Stateful MCP stdio session tracking the negotiated protocol version and optional category filter.
#[derive(Debug, Default)]
pub struct McpSession {
    negotiated_version: Option<&'static str>,
    allowed_categories: Option<Vec<ToolCategory>>,
}

impl McpSession {
    /// Creates a new MCP session exposing all registered tools.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a new MCP session scoped to specific tool categories (still keeping `ferkit_pipeline` & `ferkit_detect`).
    pub fn with_categories(categories: Option<Vec<ToolCategory>>) -> Self {
        Self {
            negotiated_version: None,
            allowed_categories: categories,
        }
    }

    fn category_allowed(&self, cat: ToolCategory) -> bool {
        self.allowed_categories
            .as_ref()
            .is_none_or(|allowed| allowed.contains(&cat))
    }

    /// Processes a single JSON-RPC 2.0 message (returns `None` for valid notifications).
    pub fn handle_message(&mut self, req: &Value, registry: &ToolRegistry) -> Option<Value> {
        let Some(obj) = req.as_object() else {
            return Some(rpc_err(
                Value::Null,
                -32600,
                "Invalid Request: JSON-RPC message must be a JSON object",
            ));
        };

        let id_opt = obj.get("id");
        let is_notification = id_opt.is_none();

        if let Some(id_val) = id_opt {
            if !matches!(id_val, Value::Null | Value::Number(_) | Value::String(_)) {
                return Some(rpc_err(
                    Value::Null,
                    -32600,
                    "Invalid Request: `id` must be a string, number, or null",
                ));
            }
        }
        let req_id = id_opt.cloned().unwrap_or(Value::Null);

        if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return (!is_notification)
                .then(|| rpc_err(req_id, -32600, "Invalid Request: `jsonrpc` must be \"2.0\""));
        }

        let Some(method) = obj.get("method").and_then(Value::as_str) else {
            return (!is_notification).then(|| {
                rpc_err(
                    req_id,
                    -32600,
                    "Invalid Request: missing or non-string `method`",
                )
            });
        };

        // JSON-RPC 2.0 notifications omit `id` and expect no response frame.
        if is_notification {
            return None;
        }

        let params = match obj.get("params") {
            None | Some(Value::Null) => json!({}),
            Some(v @ Value::Object(_)) => v.clone(),
            Some(_) => {
                return Some(rpc_err(
                    req_id,
                    -32602,
                    "Invalid params: `params` must be a JSON object",
                ));
            }
        };

        match method {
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

                Some(rpc_ok(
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
            "ping" => Some(rpc_ok(req_id, json!({}))),
            "tools/list" => Some(rpc_ok(
                req_id,
                json!({
                    "tools": build_mcp_tool_list(registry, self.allowed_categories.as_deref())
                }),
            )),
            "tools/call" => Some(handle_tool_call(req_id, &params, registry, self)),
            _ => Some(rpc_err(
                req_id,
                -32601,
                format!("Method not found: `{method}`"),
            )),
        }
    }
}

/// Runs the line-delimited JSON-RPC 2.0 MCP server loop reading `stdin` and writing `stdout`.
pub fn run_stdio_server(
    registry: &ToolRegistry,
    allowed_categories: Option<Vec<ToolCategory>>,
) -> Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let mut session = McpSession::with_categories(allowed_categories);

    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(err) => {
                let resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": {
                        "code": -32700,
                        "message": format!("Parse error: {err}"),
                    }
                });
                writeln!(out, "{}", serde_json::to_string(&resp)?)?;
                out.flush()?;
                continue;
            }
        };

        if let Some(resp) = session.handle_message(&req, registry) {
            writeln!(out, "{}", serde_json::to_string(&resp)?)?;
            out.flush()?;
        }
    }
    Ok(())
}

/// Stateless helper processing a single JSON-RPC 2.0 message (returns `None` for notifications).
#[allow(dead_code)]
pub fn handle_rpc_message(req: &Value, registry: &ToolRegistry) -> Option<Value> {
    let mut session = McpSession::new();
    session.handle_message(req, registry)
}

fn build_mcp_tool_list(
    registry: &ToolRegistry,
    allowed_categories: Option<&[ToolCategory]>,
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
        tools.push(json!({
            "name": mcp_name,
            "description": format!("[{}] {}", tool.name(), tool.summary()),
            "inputSchema": {
                "type": "object",
                "properties": props,
                "required": required,
                "additionalProperties": false
            }
        }));
    }

    // Meta-tool 1: Multi-step Recipe Pipeline
    tools.push(json!({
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
    }));

    // Meta-tool 2: Heuristic Smart Detection
    tools.push(json!({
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
    }));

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
    session: &McpSession,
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

    let cancel = CancellationToken::new();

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
        let res = Pipeline::parse(recipe).and_then(|p| {
            p.execute_with_trace(registry, &ToolInput::from_text(input), &cancel, false)
        });
        return match res {
            Ok(rep) => tool_result_ok(req_id, rep.final_output.text, rep.final_output.structured),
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
        let matches = SmartDetector::detect(registry, input);
        let structured = serde_json::to_value(&matches).unwrap_or(Value::Null);
        let text = serde_json::to_string_pretty(&structured).unwrap_or_default();
        return tool_result_ok(req_id, text, Some(structured));
    }

    let lookup_id = raw_name
        .strip_prefix("ferkit_")
        .unwrap_or(raw_name)
        .replace('_', "-");
    let Some(tool) = registry.get(&lookup_id) else {
        return rpc_err(req_id, -32602, format!("Unknown FerKit tool `{raw_name}`"));
    };
    if !session.category_allowed(tool.category()) {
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

    match tool.execute(&tool_input, &opts, &cancel) {
        Ok(out) => tool_result_ok(req_id, out.text, out.structured),
        Err(err) => tool_result_err(req_id, err.to_string()),
    }
}

fn tool_result_ok(req_id: Value, text: String, structured: Option<Value>) -> Value {
    let mut result = json!({
        "content": [
            {
                "type": "text",
                "text": text
            }
        ],
        "isError": false
    });
    if let Some(st) = structured {
        result["structuredContent"] = json!({ "result": st });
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

    #[test]
    fn mcp_initialize_negotiation_list_and_call_roundtrip() {
        let reg = ToolRegistry::with_builtin_tools();
        let mut session = McpSession::new();

        let init_resp = session
            .handle_message(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "initialize",
                    "params": { "protocolVersion": "2024-11-05" }
                }),
                &reg,
            )
            .expect("initialize returns response");
        assert_eq!(init_resp["result"]["serverInfo"]["name"], "ferkit");
        assert_eq!(init_resp["result"]["protocolVersion"], "2024-11-05");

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
        assert_eq!(tools.len(), 114);

        // Verify two-pane tools expose `left` + `right` schema automatically via `is_two_pane()`
        for two_pane_name in [
            "ferkit_text_diff",
            "ferkit_json_diff",
            "ferkit_json_patch_apply",
            "ferkit_list_compare",
            "ferkit_json_schema_validate",
            "ferkit_text_similarity",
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
    fn mcp_strict_validation_returns_jsonrpc_errors() {
        let reg = ToolRegistry::with_builtin_tools();

        // Missing jsonrpc 2.0 -> -32600
        let bad_ver = handle_rpc_message(&json!({ "id": 1, "method": "ping" }), &reg).unwrap();
        assert_eq!(bad_ver["error"]["code"], -32600);

        // Missing required `input` -> -32602
        let missing_input = handle_rpc_message(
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
        let wrong_type = handle_rpc_message(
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
        let unknown_arg = handle_rpc_message(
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
