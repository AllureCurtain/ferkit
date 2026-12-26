use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use ferkit_core::{
    discover_project_recipes, CancellationToken, ProjectRecipe, ToolCategory, ToolRegistry,
};
use serde_json::{json, Value};

use super::handlers::handle_tool_call;
use super::sandbox::PathSandbox;
use super::schema::{build_mcp_router_tool_list, build_mcp_tool_list};
use super::{McpMode, McpServerConfig, DEFAULT_PROTOCOL_VERSION, SUPPORTED_PROTOCOL_VERSIONS};

/// Immutable per-call execution context passed to background MCP worker threads.
#[derive(Debug, Clone)]
pub(super) struct CallContext {
    pub(super) emit_structured: bool,
    pub(super) allowed_categories: Option<Vec<ToolCategory>>,
    pub(super) sandbox: PathSandbox,
    pub(super) recipes_dir: Option<PathBuf>,
}

impl CallContext {
    pub(super) fn category_allowed(&self, cat: ToolCategory) -> bool {
        self.allowed_categories
            .as_ref()
            .is_none_or(|allowed| allowed.contains(&cat))
    }
}

/// Action produced when parsing a single JSON-RPC 2.0 message on the reader thread.
pub(super) enum IncomingAction {
    /// Notification or ignored frame (no response emitted).
    None,
    /// Immediate lightweight response (`initialize`, `ping`, `tools/list`, `prompts/*`, or validation error).
    Respond(Value),
    /// Potentially long-running `tools/call` executed on the worker thread while the reader
    /// thread stays responsive to `notifications/cancelled`.
    ExecuteToolCall {
        req_id: Value,
        req_key: String,
        req_seq: u64,
        params: Value,
        ctx: Box<CallContext>,
        cancel: CancellationToken,
    },
}

pub(super) type InFlightMap = HashMap<String, (u64, CancellationToken)>;

/// Stateful MCP session tracking initialization state, negotiated protocol version,
/// category allowlist, exposure mode, path sandbox, recipes root, and in-flight cancellations.
#[derive(Debug, Default)]
pub struct McpSession {
    initialized: bool,
    negotiated_version: Option<&'static str>,
    allowed_categories: Option<Vec<ToolCategory>>,
    mode: McpMode,
    sandbox: PathSandbox,
    recipes_dir: Option<PathBuf>,
    next_seq: u64,
    pub(super) in_flight: Arc<Mutex<InFlightMap>>,
}

impl McpSession {
    /// Creates a new MCP session exposing all registered tools with zero filesystem access.
    #[allow(dead_code)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a new MCP session scoped to specific tool categories.
    #[allow(dead_code)]
    pub fn with_categories(categories: Option<Vec<ToolCategory>>) -> Self {
        Self::with_config(categories, McpMode::All)
    }

    /// Creates a new MCP session with explicit category allowlist and exposure mode.
    pub fn with_config(categories: Option<Vec<ToolCategory>>, mode: McpMode) -> Self {
        Self {
            initialized: false,
            negotiated_version: None,
            allowed_categories: categories,
            mode,
            sandbox: PathSandbox::default(),
            recipes_dir: None,
            next_seq: 0,
            in_flight: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Creates a new MCP session from full server configuration and a pre-validated sandbox.
    pub fn from_server_config(config: &McpServerConfig, sandbox: PathSandbox) -> Self {
        Self {
            initialized: false,
            negotiated_version: None,
            allowed_categories: config.allowed_categories.clone(),
            mode: config.mode,
            sandbox,
            recipes_dir: config.recipes_dir.clone(),
            next_seq: 0,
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
    pub(super) fn classify_message(
        &mut self,
        req: &Value,
        registry: &ToolRegistry,
    ) -> IncomingAction {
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
                    if let Some((_, token)) = removed {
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
                            },
                            "prompts": {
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
                let tools = match self.mode {
                    McpMode::All => build_mcp_tool_list(
                        registry,
                        self.allowed_categories.as_deref(),
                        &self.sandbox,
                        self.supports_annotations(),
                        self.supports_structured_content(),
                    ),
                    McpMode::Router => build_mcp_router_tool_list(
                        &self.sandbox,
                        self.supports_annotations(),
                        self.supports_structured_content(),
                    ),
                };
                IncomingAction::Respond(rpc_ok(req_id, json!({ "tools": tools })))
            }
            "prompts/list" => {
                if !self.initialized {
                    return IncomingAction::Respond(rpc_err(
                        req_id,
                        -32002,
                        "Server not initialized: call `initialize` before `prompts/list`",
                    ));
                }
                let recipes = discover_allowed_recipes(
                    self.recipes_dir.as_deref(),
                    self.allowed_categories.as_deref(),
                    registry,
                );
                let prompts: Vec<Value> = recipes
                    .iter()
                    .map(|recipe| {
                        let description = recipe.description.clone().unwrap_or_else(|| {
                            format!("FerKit project recipe: {}", recipe.recipe_expr)
                        });
                        json!({
                            "name": recipe.name,
                            "description": description,
                            "arguments": [
                                {
                                    "name": "input",
                                    "description": "Input payload fed into step 1 of the recipe",
                                    "required": false
                                },
                                {
                                    "name": "overrides",
                                    "description": "Optional per-step option overrides (e.g. `1.key=value`)",
                                    "required": false
                                }
                            ]
                        })
                    })
                    .collect();
                IncomingAction::Respond(rpc_ok(req_id, json!({ "prompts": prompts })))
            }
            "prompts/get" => {
                if !self.initialized {
                    return IncomingAction::Respond(rpc_err(
                        req_id,
                        -32002,
                        "Server not initialized: call `initialize` before `prompts/get`",
                    ));
                }
                let Some(name) = params.get("name").and_then(Value::as_str) else {
                    return IncomingAction::Respond(rpc_err(
                        req_id,
                        -32602,
                        "Invalid params: missing required string `name`",
                    ));
                };
                let recipes = discover_allowed_recipes(
                    self.recipes_dir.as_deref(),
                    self.allowed_categories.as_deref(),
                    registry,
                );
                let Some(recipe) = find_recipe_by_name(&recipes, name) else {
                    return IncomingAction::Respond(rpc_err(
                        req_id,
                        -32602,
                        format!("Unknown recipe prompt `{name}`"),
                    ));
                };
                let prompt_args = params.get("arguments").and_then(Value::as_object);
                let input_hint = prompt_args
                    .and_then(|m| m.get("input"))
                    .and_then(Value::as_str);
                let overrides_hint = prompt_args
                    .and_then(|m| m.get("overrides"))
                    .and_then(Value::as_str);

                let description = recipe.description.clone().unwrap_or_else(|| {
                    format!(
                        "FerKit project recipe `{}` ({})",
                        recipe.name, recipe.recipe_expr
                    )
                });
                let mut text = format!("Run FerKit project recipe `{}`.", recipe.name);
                if let Some(desc) = &recipe.description {
                    text.push_str(&format!("\nDescription: {desc}"));
                }
                if let Some(when) = &recipe.when_to_use {
                    text.push_str(&format!("\nWhen to use: {when}"));
                }
                text.push_str(&format!(
                    "\nPipeline: `{}`\nSteps: {}",
                    recipe.recipe_expr,
                    recipe.steps.join(" -> ")
                ));
                if let Some(inputs) = &recipe.inputs {
                    text.push_str("\nInputs:");
                    if !inputs.kind.is_empty() {
                        text.push_str(&format!(" kind=`{}`", inputs.kind));
                    }
                    if let Some(desc) = &inputs.description {
                        text.push_str(&format!(" — {desc}"));
                    }
                    if let Some(left) = &inputs.left {
                        text.push_str(&format!("\n  left: {left}"));
                    }
                    if let Some(right) = &inputs.right {
                        text.push_str(&format!("\n  right: {right}"));
                    }
                }
                if !recipe.assertions.is_empty() {
                    text.push_str("\nGate assertions:");
                    for a in &recipe.assertions {
                        match &a.message {
                            Some(msg) => {
                                text.push_str(&format!("\n  - `{}` (`{}`): {msg}", a.name, a.expr));
                            }
                            None => {
                                text.push_str(&format!("\n  - `{}` (`{}`)", a.name, a.expr));
                            }
                        }
                    }
                }
                let call_hint = if recipe
                    .inputs
                    .as_ref()
                    .is_some_and(|i| i.kind.eq_ignore_ascii_case("two-pane"))
                {
                    format!(
                        "\n\nCall `ferkit_pipeline` with `{{\"recipe_name\": \"{}\", \"left\": \"...\", \"right\": \"...\"}}`.",
                        recipe.name
                    )
                } else {
                    format!(
                        "\n\nCall `ferkit_pipeline` with `{{\"recipe_name\": \"{}\", \"input\": \"...\"}}`.",
                        recipe.name
                    )
                };
                text.push_str(&call_hint);
                if let Some(inp) = input_hint {
                    text.push_str(&format!("\nProvided input:\n{inp}"));
                }
                if let Some(ov) = overrides_hint {
                    text.push_str(&format!("\nProvided overrides: {ov}"));
                }

                IncomingAction::Respond(rpc_ok(
                    req_id,
                    json!({
                        "description": description,
                        "messages": [
                            {
                                "role": "user",
                                "content": {
                                    "type": "text",
                                    "text": text
                                }
                            }
                        ]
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
                self.next_seq = self.next_seq.wrapping_add(1);
                let req_seq = self.next_seq;
                if let Ok(mut map) = self.in_flight.lock() {
                    if map.contains_key(&req_key) {
                        return IncomingAction::Respond(rpc_err(
                            req_id,
                            -32600,
                            "Invalid Request: duplicate in-flight request id",
                        ));
                    }
                    map.insert(req_key.clone(), (req_seq, cancel.clone()));
                }
                let ctx = Box::new(CallContext {
                    emit_structured: self.supports_structured_content(),
                    allowed_categories: self.allowed_categories.clone(),
                    sandbox: self.sandbox.clone(),
                    recipes_dir: self.recipes_dir.clone(),
                });
                IncomingAction::ExecuteToolCall {
                    req_id,
                    req_key,
                    req_seq,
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
                req_seq,
                params,
                ctx,
                cancel,
            } => {
                let resp = handle_tool_call(req_id, &params, registry, &ctx, &cancel, None);
                remove_in_flight(&self.in_flight, &req_key, req_seq);
                Some(resp)
            }
        }
    }
}

pub(super) fn discover_allowed_recipes(
    recipes_dir: Option<&Path>,
    allowed_categories: Option<&[ToolCategory]>,
    registry: &ToolRegistry,
) -> Vec<ProjectRecipe> {
    let root = match recipes_dir {
        Some(dir) => dir.to_path_buf(),
        None => match std::env::current_dir() {
            Ok(dir) => dir,
            Err(_) => return Vec::new(),
        },
    };
    let mut recipes = discover_project_recipes(&root, registry);
    if let Some(allowed) = allowed_categories {
        recipes.retain(|recipe| {
            recipe.steps.iter().all(|step_id| {
                registry
                    .get(step_id)
                    .is_some_and(|tool| allowed.contains(&tool.category()))
            })
        });
    }
    recipes
}

pub(super) fn find_recipe_by_name<'a>(
    recipes: &'a [ProjectRecipe],
    raw: &str,
) -> Option<&'a ProjectRecipe> {
    let normalized = raw.trim().strip_suffix(".json").unwrap_or(raw.trim());
    recipes
        .iter()
        .find(|r| r.name.eq_ignore_ascii_case(normalized))
}

pub(super) fn remove_in_flight(in_flight: &Mutex<InFlightMap>, req_key: &str, req_seq: u64) {
    if let Ok(mut map) = in_flight.lock() {
        if map.get(req_key).is_some_and(|(seq, _)| *seq == req_seq) {
            map.remove(req_key);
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

pub(super) fn rpc_ok(id: Value, result: Value) -> Value {
    let mut obj = serde_json::Map::with_capacity(3);
    obj.insert("jsonrpc".to_owned(), Value::String("2.0".to_owned()));
    obj.insert("id".to_owned(), id);
    obj.insert("result".to_owned(), result);
    Value::Object(obj)
}

pub(super) fn rpc_err(id: Value, code: i32, message: impl Into<String>) -> Value {
    let mut error = serde_json::Map::with_capacity(2);
    error.insert("code".to_owned(), Value::from(code));
    error.insert("message".to_owned(), Value::String(message.into()));
    let mut obj = serde_json::Map::with_capacity(3);
    obj.insert("jsonrpc".to_owned(), Value::String("2.0".to_owned()));
    obj.insert("id".to_owned(), id);
    obj.insert("error".to_owned(), Value::Object(error));
    Value::Object(obj)
}
