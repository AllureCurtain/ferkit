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
    CancellationToken, Pipeline, SmartDetector, Tool, ToolCategory, ToolInput, ToolOptions,
    ToolOutput, ToolRegistry,
};
use serde_json::{json, Map, Value};

/// MCP protocol revisions supported by this server (newest first).
const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";
/// Maximum MCP payload size (6 MiB) for text responses, image attachments, and binary files.
const MAX_MCP_PAYLOAD_BYTES: usize = 6 * 1024 * 1024;

/// Preset MCP category allowlist profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum McpProfile {
    Full,
    Core,
    Web,
    Crypto,
    Data,
    Docs,
    Minimal,
}

impl McpProfile {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Core => "core",
            Self::Web => "web",
            Self::Crypto => "crypto",
            Self::Data => "data",
            Self::Docs => "docs",
            Self::Minimal => "minimal",
        }
    }

    pub fn categories(self) -> Option<Vec<ToolCategory>> {
        match self {
            Self::Full => None,
            Self::Core => Some(vec![
                ToolCategory::JsonData,
                ToolCategory::Codec,
                ToolCategory::TextDiff,
            ]),
            Self::Web => Some(vec![
                ToolCategory::JsonData,
                ToolCategory::Codec,
                ToolCategory::NetworkWeb,
                ToolCategory::FormatDev,
            ]),
            Self::Crypto => Some(vec![ToolCategory::CryptoAuth, ToolCategory::Codec]),
            Self::Data => Some(vec![ToolCategory::JsonData, ToolCategory::TableData]),
            Self::Docs => Some(vec![ToolCategory::FileDocs, ToolCategory::FormatDev]),
            Self::Minimal => Some(vec![ToolCategory::JsonData, ToolCategory::Codec]),
        }
    }
}

/// MCP tool exposure mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum)]
pub enum McpMode {
    /// Expose every allowed atomic tool plus `ferkit_pipeline` and `ferkit_detect`.
    #[default]
    All,
    /// Expose only 5 compact meta-tools (`ferkit_search_tools`, `ferkit_describe_tool`,
    /// `ferkit_run`, `ferkit_pipeline`, `ferkit_detect`) to save 95%+ context tokens.
    Router,
}

impl McpMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Router => "router",
        }
    }
}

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
        req_seq: u64,
        params: Value,
        ctx: CallContext,
        cancel: CancellationToken,
    },
}

type InFlightMap = HashMap<String, (u64, CancellationToken)>;

/// Stateful MCP stdio session tracking initialization state, negotiated protocol version,
/// category allowlist, exposure mode, and shared in-flight cancellation tokens.
#[derive(Debug, Default)]
pub struct McpSession {
    initialized: bool,
    negotiated_version: Option<&'static str>,
    allowed_categories: Option<Vec<ToolCategory>>,
    mode: McpMode,
    next_seq: u64,
    in_flight: Arc<Mutex<InFlightMap>>,
}

impl McpSession {
    /// Creates a new MCP session exposing all registered tools.
    #[cfg(test)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a new MCP session scoped to specific tool categories (still keeping `ferkit_pipeline` & `ferkit_detect`).
    #[cfg(test)]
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
                        self.supports_annotations(),
                        self.supports_structured_content(),
                    ),
                    McpMode::Router => build_mcp_router_tool_list(
                        self.supports_annotations(),
                        self.supports_structured_content(),
                    ),
                };
                IncomingAction::Respond(rpc_ok(req_id, json!({ "tools": tools })))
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
                let ctx = CallContext {
                    emit_structured: self.supports_structured_content(),
                    allowed_categories: self.allowed_categories.clone(),
                };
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
    #[cfg(test)]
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
                let resp = handle_tool_call(req_id, &params, registry, &ctx, &cancel);
                remove_in_flight(&self.in_flight, &req_key, req_seq);
                Some(resp)
            }
        }
    }
}

fn remove_in_flight(in_flight: &Mutex<InFlightMap>, req_key: &str, req_seq: u64) {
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

enum WorkerJob {
    Emit(Value),
    ToolCall {
        req_id: Value,
        req_key: String,
        req_seq: u64,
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
    mode: McpMode,
    jobs: u8,
) -> Result<()> {
    let mut session = McpSession::with_config(allowed_categories, mode);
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
                            req_seq,
                            params,
                            ctx,
                            cancel,
                        } => {
                            let started = Instant::now();
                            let resp = handle_tool_call(req_id, &params, registry, &ctx, &cancel);
                            remove_in_flight(&in_flight, &req_key, req_seq);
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
                    req_seq,
                    params,
                    ctx,
                    cancel,
                } => {
                    let job = WorkerJob::ToolCall {
                        req_id,
                        req_key,
                        req_seq,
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
            req_id,
            req_key,
            req_seq,
            ..
        })) => {
            remove_in_flight(&session.in_flight, &req_key, req_seq);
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
pub fn render_client_config(
    client: &str,
    categories: &[ToolCategory],
    profile: Option<McpProfile>,
    mode: McpMode,
) -> Result<String> {
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.into_os_string().into_string().ok())
        .unwrap_or_else(|| "ferkit".to_owned());

    let mut args: Vec<String> = vec!["mcp".to_owned()];
    if mode != McpMode::All {
        args.push("--mode".to_owned());
        args.push(mode.as_str().to_owned());
    }
    if let Some(p) = profile {
        args.push("--profile".to_owned());
        args.push(p.as_str().to_owned());
    } else if !categories.is_empty() {
        let joined = categories
            .iter()
            .map(ToolCategory::slug)
            .collect::<Vec<_>>()
            .join(",");
        args.push("--categories".to_owned());
        args.push(joined);
    }

    match client {
        "codex" => Ok(format!(
            "[mcp_servers.ferkit]\ncommand = {}\nargs = {}",
            serde_json::to_string(&exe)?,
            serde_json::to_string(&args)?
        )),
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
#[cfg(test)]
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

fn build_tool_input_schema(tool: &dyn Tool) -> Value {
    let mut props = Map::new();
    if tool.is_two_pane() {
        let (left_desc, right_desc) = if tool.accepts_directory() {
            (
                "Left / primary JSON directory manifest (`{\"entries\":[{\"path\":\"...\",\"kind\":\"file\",\"data\":\"data:...;base64,...\"}]}`)",
                "Right / secondary JSON directory manifest (`{\"entries\":[{\"path\":\"...\",\"kind\":\"file\",\"data\":\"data:...;base64,...\"}]}`)",
            )
        } else if tool.accepts_binary_pair() {
            (
                "Left / primary binary payload (Base64 Data URI such as `data:<mime>;base64,...` or text)",
                "Right / secondary binary payload (Base64 Data URI such as `data:<mime>;base64,...` or text)",
            )
        } else {
            (
                "Left / primary text buffer",
                "Right / secondary text buffer",
            )
        };
        props.insert(
            "left".to_owned(),
            json!({ "type": "string", "description": left_desc }),
        );
        props.insert(
            "right".to_owned(),
            json!({ "type": "string", "description": right_desc }),
        );
    } else {
        let input_desc = if tool.accepts_multi_file_manifest() {
            "JSON multi-file manifest (`{\"files\":[{\"data\":\"data:application/pdf;base64,...\"}]}`)"
        } else if tool.accepts_directory() {
            "JSON directory manifest (`{\"entries\":[{\"path\":\"...\",\"kind\":\"file\",\"data\":\"data:...;base64,...\"}]}`)"
        } else {
            "Primary UTF-8 input payload (or Base64 Data URI `data:<mime>;base64,...` for binary tools)"
        };
        props.insert(
            "input".to_owned(),
            json!({ "type": "string", "description": input_desc }),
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

    json!({
        "type": "object",
        "properties": props,
        "required": required,
        "additionalProperties": false
    })
}

fn attach_tool_metadata(
    entry: &mut Value,
    idempotent: bool,
    include_annotations: bool,
    include_output_schema: bool,
) {
    if include_annotations {
        entry["annotations"] = build_tool_annotations(idempotent);
    }
    if include_output_schema {
        entry["outputSchema"] = generic_output_schema();
    }
}

fn build_pipeline_tool_entry(include_annotations: bool, include_output_schema: bool) -> Value {
    let mut entry = json!({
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
    attach_tool_metadata(
        &mut entry,
        false,
        include_annotations,
        include_output_schema,
    );
    entry
}

fn build_detect_tool_entry(include_annotations: bool, include_output_schema: bool) -> Value {
    let mut entry = json!({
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
    attach_tool_metadata(&mut entry, true, include_annotations, include_output_schema);
    entry
}

fn build_mcp_router_tool_list(
    include_annotations: bool,
    include_output_schema: bool,
) -> Vec<Value> {
    let mut search_entry = json!({
        "name": "ferkit_search_tools",
        "description": "Search allowed FerKit tools by keyword or category slug; returns compact tool IDs, names, summaries, and input modes.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Optional fuzzy search query across tool IDs, names, aliases, and keywords"
                },
                "category": {
                    "type": "string",
                    "description": "Optional category slug filter (e.g. `json-data`, `codec`, `crypto-auth`, `table-data`, `file-docs`)"
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 200,
                    "default": 20,
                    "description": "Maximum number of matching tools to return (1..=200, default 20)"
                }
            },
            "required": [],
            "additionalProperties": false
        }
    });
    attach_tool_metadata(
        &mut search_entry,
        true,
        include_annotations,
        include_output_schema,
    );

    let mut describe_entry = json!({
        "name": "ferkit_describe_tool",
        "description": "Return the full JSON Schema, options, and input capabilities for one allowed FerKit tool before calling `ferkit_run`.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "tool": {
                    "type": "string",
                    "description": "Tool ID, alias, or MCP name (e.g. `json-format`, `jq`, or `ferkit_json_format`)"
                }
            },
            "required": ["tool"],
            "additionalProperties": false
        }
    });
    attach_tool_metadata(
        &mut describe_entry,
        true,
        include_annotations,
        include_output_schema,
    );

    let mut run_entry = json!({
        "name": "ferkit_run",
        "description": "Execute any single allowed FerKit tool by ID with validated options (use `ferkit_search_tools` and `ferkit_describe_tool` to discover tools and options).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "tool": {
                    "type": "string",
                    "description": "Tool ID, alias, or MCP name (e.g. `json-format`, `base64-encode`, `text-diff`)"
                },
                "input": {
                    "type": "string",
                    "description": "Primary input payload for single-pane tools"
                },
                "left": {
                    "type": "string",
                    "description": "Left / primary payload for two-pane tools"
                },
                "right": {
                    "type": "string",
                    "description": "Right / secondary payload for two-pane tools"
                },
                "options": {
                    "type": "object",
                    "description": "Optional key-value options object matching the tool's option schema"
                }
            },
            "required": ["tool"],
            "additionalProperties": false
        }
    });
    attach_tool_metadata(
        &mut run_entry,
        false,
        include_annotations,
        include_output_schema,
    );

    vec![
        search_entry,
        describe_entry,
        run_entry,
        build_pipeline_tool_entry(include_annotations, include_output_schema),
        build_detect_tool_entry(include_annotations, include_output_schema),
    ]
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
        let mcp_name = format!("ferkit_{}", tool.id().replace('-', "_"));
        let mut entry = json!({
            "name": mcp_name,
            "description": format!("[{}] {}", tool.name(), tool.summary()),
            "inputSchema": build_tool_input_schema(tool.as_ref())
        });
        attach_tool_metadata(
            &mut entry,
            tool.is_deterministic(),
            include_annotations,
            include_output_schema,
        );
        tools.push(entry);
    }

    tools.push(build_pipeline_tool_entry(
        include_annotations,
        include_output_schema,
    ));
    tools.push(build_detect_tool_entry(
        include_annotations,
        include_output_schema,
    ));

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

    if raw_name == "ferkit_search_tools" {
        return handle_search_tools(req_id, args, registry, ctx, emit_structured);
    }

    if raw_name == "ferkit_describe_tool" {
        return handle_describe_tool(req_id, args, registry, ctx, emit_structured);
    }

    if raw_name == "ferkit_run" {
        return handle_router_run(req_id, args, registry, ctx, cancel, emit_structured);
    }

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

fn resolve_tool_ref(registry: &ToolRegistry, raw: &str) -> Option<Arc<dyn Tool>> {
    if let Some(tool) = registry.get(raw) {
        return Some(tool);
    }
    let normalized = raw.strip_prefix("ferkit_").unwrap_or(raw).replace('_', "-");
    registry.get(&normalized)
}

fn handle_search_tools(
    req_id: Value,
    args: &Map<String, Value>,
    registry: &ToolRegistry,
    ctx: &CallContext,
    emit_structured: bool,
) -> Value {
    if let Err(msg) = reject_unknown_keys(args, &["query", "category", "limit"]) {
        return rpc_err(req_id, -32602, msg);
    }
    let query = match optional_string_arg(args, "query") {
        Ok(s) => s.trim(),
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    let category_filter = match args.get("category") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(Value::String(s)) => match ToolCategory::from_slug(s) {
            Some(cat) => Some(cat),
            None => {
                let valid = ToolCategory::ALL
                    .iter()
                    .map(ToolCategory::slug)
                    .collect::<Vec<_>>()
                    .join(", ");
                return rpc_err(
                    req_id,
                    -32602,
                    format!("Invalid params: unknown category `{s}` (valid: {valid})"),
                );
            }
        },
        Some(_) => {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: `category` must be a string",
            )
        }
    };
    let limit = match args.get("limit") {
        None | Some(Value::Null) => 20usize,
        Some(v) => match v.as_i64() {
            Some(n) if (1..=200).contains(&n) => n as usize,
            _ => {
                return rpc_err(
                    req_id,
                    -32602,
                    "Invalid params: `limit` must be an integer between 1 and 200",
                );
            }
        },
    };

    let mut candidates = if query.is_empty() {
        registry.list().to_vec()
    } else {
        registry.search(query)
    };
    candidates.retain(|t| {
        ctx.category_allowed(t.category()) && category_filter.is_none_or(|cat| t.category() == cat)
    });
    candidates.truncate(limit);

    let items: Vec<Value> = candidates
        .iter()
        .map(|t| {
            json!({
                "id": t.id(),
                "name": t.name(),
                "summary": t.summary(),
                "category": t.category().slug(),
                "is_two_pane": t.is_two_pane(),
                "accepts_empty_input": t.accepts_empty_input(),
            })
        })
        .collect();
    let structured = Value::Array(items);
    let text = serde_json::to_string_pretty(&structured).unwrap_or_default();
    let out = ToolOutput::with_structured(text, structured);
    tool_result_ok(req_id, &out, emit_structured)
}

fn handle_describe_tool(
    req_id: Value,
    args: &Map<String, Value>,
    registry: &ToolRegistry,
    ctx: &CallContext,
    emit_structured: bool,
) -> Value {
    if let Err(msg) = reject_unknown_keys(args, &["tool"]) {
        return rpc_err(req_id, -32602, msg);
    }
    let raw_tool = match require_string_arg(args, "tool") {
        Ok(s) => s,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    let Some(tool) = resolve_tool_ref(registry, raw_tool) else {
        return rpc_err(req_id, -32602, format!("Unknown FerKit tool `{raw_tool}`"));
    };
    if !ctx.category_allowed(tool.category()) {
        return rpc_err(
            req_id,
            -32602,
            format!(
                "Tool `{}` is excluded by active MCP category filter (`{}`)",
                tool.id(),
                tool.category().slug()
            ),
        );
    }
    let options_detail: Vec<Value> = tool
        .options_schema()
        .into_iter()
        .map(|spec| {
            json!({
                "key": spec.key,
                "label": spec.label,
                "description": spec.description,
                "schema": spec.to_json_schema(),
            })
        })
        .collect();
    let structured = json!({
        "id": tool.id(),
        "mcp_name": format!("ferkit_{}", tool.id().replace('-', "_")),
        "name": tool.name(),
        "summary": tool.summary(),
        "category": tool.category().slug(),
        "is_two_pane": tool.is_two_pane(),
        "accepts_empty_input": tool.accepts_empty_input(),
        "accepts_binary_pair": tool.accepts_binary_pair(),
        "accepts_directory": tool.accepts_directory(),
        "accepts_multi_file_manifest": tool.accepts_multi_file_manifest(),
        "is_deterministic": tool.is_deterministic(),
        "aliases": tool.aliases(),
        "inputSchema": build_tool_input_schema(tool.as_ref()),
        "options": options_detail,
    });
    let text = serde_json::to_string_pretty(&structured).unwrap_or_default();
    let out = ToolOutput::with_structured(text, structured);
    tool_result_ok(req_id, &out, emit_structured)
}

fn handle_router_run(
    req_id: Value,
    args: &Map<String, Value>,
    registry: &ToolRegistry,
    ctx: &CallContext,
    cancel: &CancellationToken,
    emit_structured: bool,
) -> Value {
    if let Err(msg) = reject_unknown_keys(args, &["tool", "input", "left", "right", "options"]) {
        return rpc_err(req_id, -32602, msg);
    }
    let raw_tool = match require_string_arg(args, "tool") {
        Ok(s) => s,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    let Some(tool) = resolve_tool_ref(registry, raw_tool) else {
        return rpc_err(req_id, -32602, format!("Unknown FerKit tool `{raw_tool}`"));
    };
    if !ctx.category_allowed(tool.category()) {
        return rpc_err(
            req_id,
            -32602,
            format!(
                "Tool `{}` is excluded by active MCP category filter (`{}`)",
                tool.id(),
                tool.category().slug()
            ),
        );
    }

    let empty_opts = Map::new();
    let opt_map = match args.get("options") {
        None | Some(Value::Null) => &empty_opts,
        Some(Value::Object(m)) => m,
        Some(_) => {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: `options` must be a JSON object",
            )
        }
    };

    let tool_input = if tool.is_two_pane() {
        if args.contains_key("input") {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: two-pane tool requires `left` and `right` instead of `input`",
            );
        }
        let left = match require_string_arg(args, "left") {
            Ok(s) => s,
            Err(msg) => return rpc_err(req_id, -32602, msg),
        };
        let right = match require_string_arg(args, "right") {
            Ok(s) => s,
            Err(msg) => return rpc_err(req_id, -32602, msg),
        };
        ToolInput::from_pair(left, right)
    } else {
        if args.contains_key("left") || args.contains_key("right") {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: single-pane tool accepts `input` instead of `left`/`right`",
            );
        }
        if tool.accepts_empty_input() {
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
        }
    };

    let schema = tool.options_schema();
    let opts = match ToolOptions::from_json_object(&schema, opt_map, &[]) {
        Ok(o) => o,
        Err(err) => return rpc_err(req_id, -32602, format!("Invalid params: {err}")),
    };

    match tool.execute(&tool_input, &opts, cancel) {
        Ok(out) => tool_result_ok(req_id, &out, emit_structured),
        Err(err) => tool_result_err(req_id, err.to_string()),
    }
}

fn mime_to_extension(mime: &str) -> &'static str {
    let base = mime.split(';').next().unwrap_or(mime).trim();
    match base {
        "application/pdf" => "pdf",
        "application/zip" => "zip",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => "xlsx",
        "application/vnd.oasis.opendocument.spreadsheet" => "ods",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "docx",
        _ => "bin",
    }
}

fn tool_result_ok(req_id: Value, out: &ToolOutput, emit_structured: bool) -> Value {
    let resolved_image = out
        .resolved_binary()
        .filter(|(_, mime)| mime.starts_with("image/"));

    let attachment = out
        .binary
        .as_ref()
        .filter(|b| !b.mime.starts_with("image/"));
    let content = if let Some(file) = attachment {
        if file.bytes.len() > MAX_MCP_PAYLOAD_BYTES {
            return tool_result_err(req_id, "File exceeds the 6 MiB MCP attachment limit".into());
        }
        let ext = mime_to_extension(&file.mime);
        let mut items = vec![json!({
            "type": "resource",
            "resource": {
                "uri": format!("ferkit://output/result.{ext}"),
                "mimeType": file.mime,
                "blob": STANDARD.encode(&file.bytes),
            }
        })];
        if !out.text.is_empty() && out.text.len() <= MAX_MCP_PAYLOAD_BYTES {
            items.push(json!({
                "type": "text",
                "text": out.text,
            }));
        }
        Value::Array(items)
    } else if let Some((bytes, mime)) = &resolved_image {
        if bytes.len() > MAX_MCP_PAYLOAD_BYTES {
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
        if out.text.len() > MAX_MCP_PAYLOAD_BYTES {
            return tool_result_err(req_id, "Output exceeds the 6 MiB MCP response limit".into());
        }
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
        let over_resp = tool_result_ok(json!(1), &oversized_text, true);
        assert_eq!(over_resp["result"]["isError"], true);
        assert!(over_resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("6 MiB"));

        // Generalized non-image binary attachment (arbitrary MIME type) -> MCP EmbeddedResource
        let custom_bin = ToolOutput::text("summary")
            .with_binary(b"hello-bin".to_vec(), "application/octet-stream");
        let bin_resp = tool_result_ok(json!(2), &custom_bin, false);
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
        let pdf_resp = tool_result_ok(json!(3), &pdf_bin, false);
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
}
