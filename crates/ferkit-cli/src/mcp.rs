//! Zero-overhead Model Context Protocol (MCP) JSON-RPC 2.0 server over `stdio` and local Streamable HTTP.
//!
//! Exposes every atomic tool registered in `ferkit-core` (plus `ferkit_pipeline`, `ferkit_detect`,
//! and `ferkit_list_recipes`) to AI Coding Agents (Claude Code, Cursor, Codex, Windsurf, etc.)
//! via `ferkit mcp`.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use ferkit_core::{
    discover_project_recipes, BinarySource, CancellationToken, Pipeline, ProjectRecipe,
    RecipeOverride, SmartDetector, Tool, ToolCategory, ToolInput, ToolOptions, ToolOutput,
    ToolRegistry,
};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

/// MCP protocol revisions supported by this server (newest first).
const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";
/// Maximum MCP payload size (6 MiB) for text responses, image attachments, and binary files.
const MAX_MCP_PAYLOAD_BYTES: usize = 6 * 1024 * 1024;
/// Maximum HTTP header block size (64 KiB) for Streamable HTTP transport.
const MAX_HTTP_HEADER_BYTES: usize = 64 * 1024;
/// Maximum HTTP request body size (12 MiB) for Streamable HTTP transport.
const MAX_HTTP_BODY_BYTES: usize = MAX_MCP_PAYLOAD_BYTES * 2;

static HTTP_SESSION_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Shared line-delimited JSON-RPC frame writer protected by a mutex so concurrent worker
/// threads never interleave partial frames.
type SharedWriter = Arc<Mutex<Box<dyn Write + Send>>>;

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
    /// Expose every allowed atomic tool plus `ferkit_pipeline`, `ferkit_detect`, and `ferkit_list_recipes`.
    #[default]
    All,
    /// Expose only 6 compact meta-tools (`ferkit_search_tools`, `ferkit_describe_tool`,
    /// `ferkit_run`, `ferkit_pipeline`, `ferkit_detect`, `ferkit_list_recipes`) to save 95%+ context tokens.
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

/// Full configuration for launching the FerKit MCP server (stdio or local Streamable HTTP).
#[derive(Debug, Clone, Default)]
pub struct McpServerConfig {
    pub allowed_categories: Option<Vec<ToolCategory>>,
    pub mode: McpMode,
    pub jobs: u8,
    pub allow_dirs: Vec<PathBuf>,
    pub allow_write_dirs: Vec<PathBuf>,
    pub recipes_dir: Option<PathBuf>,
    pub http_bind: Option<String>,
}

/// Options for rendering MCP client configuration snippets (`ferkit mcp print-config`).
#[derive(Debug, Clone, Default)]
pub struct ClientConfigOptions<'a> {
    pub categories: &'a [ToolCategory],
    pub profile: Option<McpProfile>,
    pub mode: McpMode,
    pub allow_dirs: &'a [PathBuf],
    pub allow_write_dirs: &'a [PathBuf],
    pub recipes_dir: Option<&'a Path>,
}

/// Canonicalized local filesystem sandbox governing `--allow-dir` (read-only) and
/// `--allow-write-dir` (atomic write) roots.
#[derive(Debug, Clone, Default)]
pub struct PathSandbox {
    read_roots: Vec<PathBuf>,
    write_roots: Vec<PathBuf>,
}

impl PathSandbox {
    /// Canonicalizes and validates all configured read and write directories up front.
    pub fn from_dirs(allow_dirs: &[PathBuf], allow_write_dirs: &[PathBuf]) -> Result<Self> {
        let mut read_roots = Vec::with_capacity(allow_dirs.len());
        for dir in allow_dirs {
            let canonical = fs::canonicalize(dir).with_context(|| {
                format!(
                    "--allow-dir `{}` does not exist or cannot be canonicalized",
                    dir.display()
                )
            })?;
            if !canonical.is_dir() {
                anyhow::bail!("--allow-dir `{}` is not a directory", dir.display());
            }
            if !read_roots.contains(&canonical) {
                read_roots.push(canonical);
            }
        }

        let mut write_roots = Vec::with_capacity(allow_write_dirs.len());
        for dir in allow_write_dirs {
            let canonical = fs::canonicalize(dir).with_context(|| {
                format!(
                    "--allow-write-dir `{}` does not exist or cannot be canonicalized",
                    dir.display()
                )
            })?;
            if !canonical.is_dir() {
                anyhow::bail!("--allow-write-dir `{}` is not a directory", dir.display());
            }
            if !write_roots.contains(&canonical) {
                write_roots.push(canonical);
            }
        }

        Ok(Self {
            read_roots,
            write_roots,
        })
    }

    pub fn has_read_access(&self) -> bool {
        !self.read_roots.is_empty()
    }

    pub fn has_write_access(&self) -> bool {
        !self.write_roots.is_empty()
    }

    /// Resolves a read path, following symlinks and verifying the canonical target resides
    /// inside at least one configured `--allow-dir` root.
    pub fn resolve_read_path(&self, raw: &str) -> Result<PathBuf, String> {
        if self.read_roots.is_empty() {
            return Err(
                "Local file read access is disabled (start server with --allow-dir)".to_owned(),
            );
        }
        validate_raw_path(raw)?;
        let canonical = fs::canonicalize(Path::new(raw))
            .map_err(|err| format!("Read path `{raw}` cannot be resolved: {err}"))?;
        if self
            .read_roots
            .iter()
            .any(|root| canonical.starts_with(root))
        {
            Ok(canonical)
        } else {
            Err(format!(
                "Read path `{raw}` escapes allowed --allow-dir roots"
            ))
        }
    }

    /// Resolves a write path, verifying its canonical parent resides inside a configured
    /// `--allow-write-dir` root and rejecting any symlink target escaping the root.
    pub fn resolve_write_path(&self, raw: &str) -> Result<PathBuf, String> {
        if self.write_roots.is_empty() {
            return Err(
                "Local file write access is disabled (start server with --allow-write-dir)"
                    .to_owned(),
            );
        }
        validate_raw_path(raw)?;
        let candidate = Path::new(raw);
        let file_name = candidate
            .file_name()
            .ok_or_else(|| format!("Write path `{raw}` must specify a file name"))?;
        if file_name == "." || file_name == ".." {
            return Err(format!("Write path `{raw}` must specify a valid file name"));
        }

        let parent = match candidate.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        let canonical_parent = fs::canonicalize(parent).map_err(|err| {
            format!("Write parent directory for `{raw}` cannot be resolved: {err}")
        })?;
        if !canonical_parent.is_dir() {
            return Err(format!("Write parent path for `{raw}` is not a directory"));
        }
        if !self
            .write_roots
            .iter()
            .any(|root| canonical_parent.starts_with(root))
        {
            return Err(format!(
                "Write path `{raw}` escapes allowed --allow-write-dir roots"
            ));
        }

        let target = canonical_parent.join(file_name);
        if let Ok(meta) = fs::symlink_metadata(&target) {
            if meta.file_type().is_symlink() {
                match fs::canonicalize(&target) {
                    Ok(resolved)
                        if self
                            .write_roots
                            .iter()
                            .any(|root| resolved.starts_with(root)) => {}
                    _ => {
                        return Err(format!(
                            "Write path `{raw}` is a symlink escaping allowed --allow-write-dir roots"
                        ));
                    }
                }
            } else if meta.is_dir() {
                return Err(format!(
                    "Write path `{raw}` points to an existing directory"
                ));
            }
        }

        Ok(target)
    }
}

fn validate_raw_path(raw: &str) -> Result<(), String> {
    if raw.trim().is_empty() {
        return Err("Invalid params: path must not be empty".to_owned());
    }
    if raw.contains('\0') {
        return Err("Invalid params: path must not contain NUL bytes".to_owned());
    }
    Ok(())
}

fn write_atomic_with_summary(
    target: &Path,
    bytes: &[u8],
    mime_type: &str,
) -> Result<Value, String> {
    let parent = target
        .parent()
        .ok_or_else(|| "Target output path has no parent directory".to_owned())?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|err| {
        format!(
            "Failed to create temporary output file in `{}`: {err}",
            parent.display()
        )
    })?;
    tmp.write_all(bytes)
        .map_err(|err| format!("Failed to write output bytes: {err}"))?;
    tmp.flush()
        .map_err(|err| format!("Failed to flush output bytes: {err}"))?;
    tmp.persist(target).map_err(|err| {
        format!(
            "Failed to atomically persist output file `{}`: {}",
            target.display(),
            err.error
        )
    })?;

    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut sha256 = String::with_capacity(64);
    for b in digest {
        let _ = write!(&mut sha256, "{b:02x}");
    }

    Ok(json!({
        "written_to": target.display().to_string(),
        "byte_len": bytes.len(),
        "mime_type": mime_type,
        "sha256": sha256,
    }))
}

/// Immutable per-call execution context passed to background MCP worker threads.
#[derive(Debug, Clone)]
struct CallContext {
    emit_structured: bool,
    allowed_categories: Option<Vec<ToolCategory>>,
    sandbox: PathSandbox,
    recipes_dir: Option<PathBuf>,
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

type InFlightMap = HashMap<String, (u64, CancellationToken)>;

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
    in_flight: Arc<Mutex<InFlightMap>>,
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
                        json!({
                            "name": recipe.name,
                            "description": format!("FerKit project recipe: {}", recipe.recipe_expr),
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

                let mut text = format!(
                    "Run FerKit project recipe `{}`.\nPipeline: `{}`\nSteps: {}\n\nCall `ferkit_pipeline` with `{{\"recipe_name\": \"{}\", \"input\": \"...\"}}`.",
                    recipe.name,
                    recipe.recipe_expr,
                    recipe.steps.join(" -> "),
                    recipe.name
                );
                if let Some(inp) = input_hint {
                    text.push_str(&format!("\nProvided input:\n{inp}"));
                }
                if let Some(ov) = overrides_hint {
                    text.push_str(&format!("\nProvided overrides: {ov}"));
                }

                IncomingAction::Respond(rpc_ok(
                    req_id,
                    json!({
                        "description": format!("FerKit project recipe `{}` ({})", recipe.name, recipe.recipe_expr),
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

fn discover_allowed_recipes(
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

fn find_recipe_by_name<'a>(recipes: &'a [ProjectRecipe], raw: &str) -> Option<&'a ProjectRecipe> {
    let normalized = raw.trim().strip_suffix(".json").unwrap_or(raw.trim());
    recipes
        .iter()
        .find(|r| r.name.eq_ignore_ascii_case(normalized))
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
        ctx: Box<CallContext>,
        cancel: CancellationToken,
    },
}

/// Unified entry point launching either the local Streamable HTTP MCP server (`--http`) or
/// the line-delimited stdio MCP server.
pub fn run_server(registry: &ToolRegistry, config: McpServerConfig) -> Result<()> {
    if config.http_bind.is_some() {
        run_http_server(registry, config)
    } else {
        let stdin = io::stdin();
        let writer: Box<dyn Write + Send> = Box::new(io::stdout());
        run_stdio_with_io(registry, config, stdin.lock(), writer)
    }
}

/// Legacy stdio entry point kept for backwards compatibility.
#[allow(dead_code)]
pub fn run_stdio_server(
    registry: &ToolRegistry,
    allowed_categories: Option<Vec<ToolCategory>>,
    mode: McpMode,
    jobs: u8,
) -> Result<()> {
    run_server(
        registry,
        McpServerConfig {
            allowed_categories,
            mode,
            jobs,
            ..Default::default()
        },
    )
}

/// Runs the line-delimited JSON-RPC 2.0 MCP server loop over arbitrary `BufRead` / `Write`
/// streams (used by both `run_server` over stdio and integration tests).
pub fn run_stdio_with_io<R: BufRead>(
    registry: &ToolRegistry,
    config: McpServerConfig,
    reader: R,
    writer: Box<dyn Write + Send>,
) -> Result<()> {
    let sandbox = PathSandbox::from_dirs(&config.allow_dirs, &config.allow_write_dirs)?;
    let jobs = config.jobs.clamp(1, 8);
    let mut session = McpSession::from_server_config(&config, sandbox);
    let shared_writer: SharedWriter = Arc::new(Mutex::new(writer));

    let (tx, rx) = mpsc::sync_channel::<WorkerJob>(32);
    let receiver = Mutex::new(rx);
    let rx = &receiver;

    std::thread::scope(move |scope| -> Result<()> {
        let mut workers = Vec::with_capacity(usize::from(jobs));
        for _ in 0..jobs {
            let in_flight = Arc::clone(&session.in_flight);
            let out_writer = Arc::clone(&shared_writer);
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
                            let resp = handle_tool_call(
                                req_id,
                                &params,
                                registry,
                                &ctx,
                                &cancel,
                                Some(&out_writer),
                            );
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
                    write_frame(&out_writer, &resp)?;
                }
                Ok(())
            }));
        }

        for line in reader.lines() {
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
                    if !queue_job(&tx, WorkerJob::Emit(resp), &session, &shared_writer)? {
                        break;
                    }
                    continue;
                }
            };

            match session.classify_message(&req, registry) {
                IncomingAction::None => {}
                IncomingAction::Respond(resp) => {
                    if !queue_job(&tx, WorkerJob::Emit(resp), &session, &shared_writer)? {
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
                    if !queue_job(&tx, job, &session, &shared_writer)? {
                        break;
                    }
                }
            }
        }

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
    writer: &SharedWriter,
) -> Result<bool> {
    match tx.try_send(job) {
        Ok(()) => {}
        Err(mpsc::TrySendError::Disconnected(_)) => return Ok(false),
        Err(mpsc::TrySendError::Full(WorkerJob::Emit(resp))) => write_frame(writer, &resp)?,
        Err(mpsc::TrySendError::Full(WorkerJob::ToolCall {
            req_id,
            req_key,
            req_seq,
            ..
        })) => {
            remove_in_flight(&session.in_flight, &req_key, req_seq);
            write_frame(writer, &rpc_err(req_id, -32000, "Server busy, retry later"))?;
        }
    }
    Ok(true)
}

fn write_frame(writer: &SharedWriter, frame: &Value) -> Result<()> {
    let line = serde_json::to_string(frame)?;
    let mut guard = writer.lock().unwrap_or_else(|e| e.into_inner());
    writeln!(guard, "{line}")?;
    guard.flush()?;
    Ok(())
}

fn emit_progress(
    writer: Option<&SharedWriter>,
    token: Option<&Value>,
    progress: usize,
    total: usize,
    message: &str,
) {
    if let (Some(w), Some(tok)) = (writer, token) {
        let frame = json!({
            "jsonrpc": "2.0",
            "method": "notifications/progress",
            "params": {
                "progressToken": tok,
                "progress": progress,
                "total": total,
                "message": message,
            }
        });
        let _ = write_frame(w, &frame);
    }
}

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

fn run_http_server(registry: &ToolRegistry, config: McpServerConfig) -> Result<()> {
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

/// Prints ready-to-paste MCP client configuration snippets for popular AI coding clients
/// with full v2 options (`--allow-dir`, `--allow-write-dir`, `--recipes-dir`).
pub fn render_client_config_with_options(
    client: &str,
    opts: &ClientConfigOptions<'_>,
) -> Result<String> {
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.into_os_string().into_string().ok())
        .unwrap_or_else(|| "ferkit".to_owned());

    let mut args: Vec<String> = vec!["mcp".to_owned()];
    if opts.mode != McpMode::All {
        args.push("--mode".to_owned());
        args.push(opts.mode.as_str().to_owned());
    }
    if let Some(p) = opts.profile {
        args.push("--profile".to_owned());
        args.push(p.as_str().to_owned());
    } else if !opts.categories.is_empty() {
        let joined = opts
            .categories
            .iter()
            .map(ToolCategory::slug)
            .collect::<Vec<_>>()
            .join(",");
        args.push("--categories".to_owned());
        args.push(joined);
    }
    for dir in opts.allow_dirs {
        args.push("--allow-dir".to_owned());
        args.push(dir.display().to_string());
    }
    for dir in opts.allow_write_dirs {
        args.push("--allow-write-dir".to_owned());
        args.push(dir.display().to_string());
    }
    if let Some(rdir) = opts.recipes_dir {
        args.push("--recipes-dir".to_owned());
        args.push(rdir.display().to_string());
    }

    match client {
        "codex" => Ok(format!(
            "[mcp_servers.ferkit]\ncommand = {}\nargs = {}",
            serde_json::to_string(&exe)?,
            serde_json::to_string(&args)?
        )),
        "claude-code" => {
            let quote_arg = |s: &str| {
                if s.contains(' ') {
                    format!("\"{s}\"")
                } else {
                    s.to_owned()
                }
            };
            let quoted_cmd = quote_arg(&exe);
            let joined_args = args
                .iter()
                .map(|a| quote_arg(a))
                .collect::<Vec<_>>()
                .join(" ");
            Ok(format!("claude mcp add ferkit -- {quoted_cmd} {joined_args}"))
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

/// Legacy client configuration renderer kept for backwards compatibility.
#[allow(dead_code)]
pub fn render_client_config(
    client: &str,
    categories: &[ToolCategory],
    profile: Option<McpProfile>,
    mode: McpMode,
) -> Result<String> {
    render_client_config_with_options(
        client,
        &ClientConfigOptions {
            categories,
            profile,
            mode,
            ..Default::default()
        },
    )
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

fn build_tool_annotations(idempotent: bool, read_only: bool) -> Value {
    json!({
        "readOnlyHint": read_only,
        "destructiveHint": false,
        "idempotentHint": idempotent,
        "openWorldHint": false
    })
}

fn build_tool_input_schema(tool: &dyn Tool, sandbox: &PathSandbox) -> Value {
    let allow_read = sandbox.has_read_access();
    let allow_write = sandbox.has_write_access();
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
        if allow_read {
            props.insert(
                "left_path".to_owned(),
                json!({
                    "type": "string",
                    "description": "Sandboxed local path for left / primary input (mutually exclusive with `left`)"
                }),
            );
            props.insert(
                "right_path".to_owned(),
                json!({
                    "type": "string",
                    "description": "Sandboxed local path for right / secondary input (mutually exclusive with `right`)"
                }),
            );
        }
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
        if allow_read {
            props.insert(
                "file_path".to_owned(),
                json!({
                    "type": "string",
                    "description": "Sandboxed local file path (mutually exclusive with `input`)"
                }),
            );
            if tool.accepts_multi_file_manifest() {
                props.insert(
                    "file_paths".to_owned(),
                    json!({
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Ordered list of sandboxed local file paths (mutually exclusive with `input` and `file_path`)"
                    }),
                );
            }
            if tool.accepts_directory() {
                props.insert(
                    "dir_path".to_owned(),
                    json!({
                        "type": "string",
                        "description": "Sandboxed local directory path (mutually exclusive with `input` and `file_path`)"
                    }),
                );
            }
        }
    }

    if allow_write {
        props.insert(
            "output_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local output file path to write the result atomically (bypasses 6 MiB JSON-RPC limit)"
            }),
        );
    }

    for spec in tool.options_schema() {
        props.insert(spec.key.to_owned(), spec.to_json_schema());
    }

    let required = if allow_read {
        json!([])
    } else if tool.is_two_pane() {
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
    read_only: bool,
    include_annotations: bool,
    include_output_schema: bool,
) {
    if include_annotations {
        entry["annotations"] = build_tool_annotations(idempotent, read_only);
    }
    if include_output_schema {
        entry["outputSchema"] = generic_output_schema();
    }
}

fn build_pipeline_tool_entry(
    sandbox: &PathSandbox,
    include_annotations: bool,
    include_output_schema: bool,
) -> Value {
    let mut props = Map::new();
    props.insert(
        "recipe".to_owned(),
        json!({
            "type": "string",
            "description": "Pipe-separated tool chain (e.g. `url-decode | base64-decode | json-query filter='.user'`; mutually exclusive with `recipe_name`)"
        }),
    );
    props.insert(
        "recipe_name".to_owned(),
        json!({
            "type": "string",
            "description": "Name of a discovered project recipe in `.ferkit/recipes/*.json` (mutually exclusive with `recipe`)"
        }),
    );
    props.insert(
        "input".to_owned(),
        json!({
            "type": "string",
            "description": "Initial input payload fed into step 1"
        }),
    );
    props.insert(
        "left".to_owned(),
        json!({
            "type": "string",
            "description": "Optional left / primary input when step 1 is a two-pane tool"
        }),
    );
    props.insert(
        "right".to_owned(),
        json!({
            "type": "string",
            "description": "Optional right / secondary input when step 1 is a two-pane tool"
        }),
    );
    props.insert(
        "overrides".to_owned(),
        json!({
            "type": "object",
            "description": "Optional step option overrides object (e.g. `{\"1.indent\": 2, \"sort_keys\": true}`)"
        }),
    );
    props.insert(
        "include_trace".to_owned(),
        json!({
            "type": "boolean",
            "description": "Include per-step timing and output byte counts in the result"
        }),
    );
    if sandbox.has_read_access() {
        props.insert(
            "file_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local file path fed into step 1 (mutually exclusive with `input`)"
            }),
        );
        props.insert(
            "left_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local file path for left input when step 1 is a two-pane tool"
            }),
        );
        props.insert(
            "right_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local file path for right input when step 1 is a two-pane tool"
            }),
        );
    }
    if sandbox.has_write_access() {
        props.insert(
            "output_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local output file path to write the final pipeline result atomically"
            }),
        );
    }

    let mut entry = json!({
        "name": "ferkit_pipeline",
        "description": "Execute a multi-step deterministic FerKit recipe pipeline (inline `recipe` or saved `recipe_name`)",
        "inputSchema": {
            "type": "object",
            "properties": props,
            "required": [],
            "additionalProperties": false
        }
    });
    attach_tool_metadata(
        &mut entry,
        false,
        !sandbox.has_write_access(),
        include_annotations,
        include_output_schema,
    );
    entry
}

fn build_detect_tool_entry(
    sandbox: &PathSandbox,
    include_annotations: bool,
    include_output_schema: bool,
) -> Value {
    let mut props = Map::new();
    props.insert(
        "input".to_owned(),
        json!({
            "type": "string",
            "description": "Sample text or Base64 Data URI (`data:<mime>;base64,...`) to classify"
        }),
    );
    if sandbox.has_read_access() {
        props.insert(
            "file_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local file path to inspect via magic bytes & heuristics (mutually exclusive with `input`)"
            }),
        );
    }
    let required = if sandbox.has_read_access() {
        json!([])
    } else {
        json!(["input"])
    };

    let mut entry = json!({
        "name": "ferkit_detect",
        "description": "Run <5ms heuristic Smart Detection on an unknown string, Data URI, or sandboxed file to identify JWT, Gzip, PNG, PDF, X.509 PEM, TOTP, HTTP headers, .env, CIDR, SQL, XML, JSON, YAML, TOML, Cron, Timestamp, Base64, etc.",
        "inputSchema": {
            "type": "object",
            "properties": props,
            "required": required,
            "additionalProperties": false
        }
    });
    attach_tool_metadata(
        &mut entry,
        true,
        !sandbox.has_write_access(),
        include_annotations,
        include_output_schema,
    );
    entry
}

fn build_list_recipes_tool_entry(
    sandbox: &PathSandbox,
    include_annotations: bool,
    include_output_schema: bool,
) -> Value {
    let mut entry = json!({
        "name": "ferkit_list_recipes",
        "description": "List discovered project recipes from `.ferkit/recipes/*.json` allowed by the active category policy.",
        "inputSchema": {
            "type": "object",
            "properties": {},
            "required": [],
            "additionalProperties": false
        }
    });
    attach_tool_metadata(
        &mut entry,
        true,
        !sandbox.has_write_access(),
        include_annotations,
        include_output_schema,
    );
    entry
}

fn build_mcp_router_tool_list(
    sandbox: &PathSandbox,
    include_annotations: bool,
    include_output_schema: bool,
) -> Vec<Value> {
    let read_only = !sandbox.has_write_access();
    let mut search_entry = json!({
        "name": "ferkit_search_tools",
        "description": "Search allowed FerKit tools by keyword or category slug; returns compact tool IDs, names, aliases, summaries, and input modes.",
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
        read_only,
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
        read_only,
        include_annotations,
        include_output_schema,
    );

    let mut run_props = Map::new();
    run_props.insert(
        "tool".to_owned(),
        json!({
            "type": "string",
            "description": "Tool ID, alias, or MCP name (e.g. `json-format`, `base64-encode`, `text-diff`)"
        }),
    );
    run_props.insert(
        "input".to_owned(),
        json!({
            "type": "string",
            "description": "Primary input payload for single-pane tools"
        }),
    );
    run_props.insert(
        "left".to_owned(),
        json!({
            "type": "string",
            "description": "Left / primary payload for two-pane tools"
        }),
    );
    run_props.insert(
        "right".to_owned(),
        json!({
            "type": "string",
            "description": "Right / secondary payload for two-pane tools"
        }),
    );
    run_props.insert(
        "options".to_owned(),
        json!({
            "type": "object",
            "description": "Optional key-value options object matching the tool's option schema"
        }),
    );
    if sandbox.has_read_access() {
        run_props.insert(
            "file_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local file path for single-pane tools"
            }),
        );
        run_props.insert(
            "file_paths".to_owned(),
            json!({
                "type": "array",
                "items": { "type": "string" },
                "description": "Ordered list of sandboxed local file paths for multi-file tools"
            }),
        );
        run_props.insert(
            "dir_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local directory path for directory tools"
            }),
        );
        run_props.insert(
            "left_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local path for left / primary input on two-pane tools"
            }),
        );
        run_props.insert(
            "right_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local path for right / secondary input on two-pane tools"
            }),
        );
    }
    if sandbox.has_write_access() {
        run_props.insert(
            "output_path".to_owned(),
            json!({
                "type": "string",
                "description": "Sandboxed local output file path to write the result atomically"
            }),
        );
    }

    let mut run_entry = json!({
        "name": "ferkit_run",
        "description": "Execute any single allowed FerKit tool by ID with validated options (use `ferkit_search_tools` and `ferkit_describe_tool` to discover tools and options).",
        "inputSchema": {
            "type": "object",
            "properties": run_props,
            "required": ["tool"],
            "additionalProperties": false
        }
    });
    attach_tool_metadata(
        &mut run_entry,
        false,
        read_only,
        include_annotations,
        include_output_schema,
    );

    vec![
        search_entry,
        describe_entry,
        run_entry,
        build_pipeline_tool_entry(sandbox, include_annotations, include_output_schema),
        build_detect_tool_entry(sandbox, include_annotations, include_output_schema),
        build_list_recipes_tool_entry(sandbox, include_annotations, include_output_schema),
    ]
}

fn build_mcp_tool_list(
    registry: &ToolRegistry,
    allowed_categories: Option<&[ToolCategory]>,
    sandbox: &PathSandbox,
    include_annotations: bool,
    include_output_schema: bool,
) -> Vec<Value> {
    let read_only = !sandbox.has_write_access();
    let mut tools = Vec::with_capacity(registry.list().len() + 3);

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
            "inputSchema": build_tool_input_schema(tool.as_ref(), sandbox)
        });
        attach_tool_metadata(
            &mut entry,
            tool.is_deterministic(),
            read_only,
            include_annotations,
            include_output_schema,
        );
        tools.push(entry);
    }

    tools.push(build_pipeline_tool_entry(
        sandbox,
        include_annotations,
        include_output_schema,
    ));
    tools.push(build_detect_tool_entry(
        sandbox,
        include_annotations,
        include_output_schema,
    ));
    tools.push(build_list_recipes_tool_entry(
        sandbox,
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

fn optional_string_arg_opt<'a>(
    args: &'a Map<String, Value>,
    key: &str,
) -> Result<Option<&'a str>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(format!("Invalid params: `{key}` must be a string")),
    }
}

fn optional_bool_arg(args: &Map<String, Value>, key: &str) -> Result<bool, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("Invalid params: `{key}` must be a boolean")),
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

fn resolve_optional_output_path(
    args: &Map<String, Value>,
    sandbox: &PathSandbox,
) -> Result<Option<PathBuf>, String> {
    match optional_string_arg_opt(args, "output_path")? {
        None => Ok(None),
        Some(raw) => sandbox.resolve_write_path(raw).map(Some),
    }
}

fn resolve_tool_input(
    tool: &dyn Tool,
    args: &Map<String, Value>,
    sandbox: &PathSandbox,
) -> Result<ToolInput, String> {
    if tool.is_two_pane() {
        if args.contains_key("input")
            || args.contains_key("file_path")
            || args.contains_key("file_paths")
            || args.contains_key("dir_path")
        {
            return Err(
                "Invalid params: two-pane tool requires `left`/`right` (or `left_path`/`right_path`) instead of `input`"
                    .to_owned(),
            );
        }

        let left_inline = optional_string_arg_opt(args, "left")?;
        let left_path_raw = optional_string_arg_opt(args, "left_path")?;
        if left_inline.is_some() && left_path_raw.is_some() {
            return Err("Invalid params: `left` and `left_path` are mutually exclusive".to_owned());
        }

        let right_inline = optional_string_arg_opt(args, "right")?;
        let right_path_raw = optional_string_arg_opt(args, "right_path")?;
        if right_inline.is_some() && right_path_raw.is_some() {
            return Err(
                "Invalid params: `right` and `right_path` are mutually exclusive".to_owned(),
            );
        }

        let left_resolved = match left_path_raw {
            Some(raw) => Some(sandbox.resolve_read_path(raw)?),
            None => None,
        };
        let right_resolved = match right_path_raw {
            Some(raw) => Some(sandbox.resolve_read_path(raw)?),
            None => None,
        };

        if left_inline.is_none() && left_resolved.is_none() {
            return Err("Invalid params: missing required argument `left`".to_owned());
        }
        if right_inline.is_none() && right_resolved.is_none() {
            return Err("Invalid params: missing required argument `right`".to_owned());
        }

        if tool.accepts_binary_pair() {
            let left_src = match (left_resolved, left_inline) {
                (Some(path), _) => BinarySource::File(path),
                (None, Some(s)) => {
                    BinarySource::from_inline(s).map_err(|e| format!("Invalid params: {e}"))?
                }
                (None, None) => {
                    return Err("Invalid params: missing required argument `left`".to_owned());
                }
            };
            let right_src = match (right_resolved, right_inline) {
                (Some(path), _) => BinarySource::File(path),
                (None, Some(s)) => {
                    BinarySource::from_inline(s).map_err(|e| format!("Invalid params: {e}"))?
                }
                (None, None) => {
                    return Err("Invalid params: missing required argument `right`".to_owned());
                }
            };
            return Ok(ToolInput::BinaryPair {
                left: left_src,
                right: right_src,
            });
        }

        let left_text = match (left_resolved, left_inline) {
            (Some(path), _) => fs::read_to_string(&path).map_err(|err| {
                format!(
                    "Failed to read `left_path` `{}` as UTF-8 text: {err}",
                    path.display()
                )
            })?,
            (None, Some(s)) => s.to_owned(),
            (None, None) => {
                return Err("Invalid params: missing required argument `left`".to_owned());
            }
        };
        let right_text = match (right_resolved, right_inline) {
            (Some(path), _) => fs::read_to_string(&path).map_err(|err| {
                format!(
                    "Failed to read `right_path` `{}` as UTF-8 text: {err}",
                    path.display()
                )
            })?,
            (None, Some(s)) => s.to_owned(),
            (None, None) => {
                return Err("Invalid params: missing required argument `right`".to_owned());
            }
        };
        return Ok(ToolInput::from_pair(left_text, right_text));
    }

    // Single-pane tool
    if args.contains_key("left")
        || args.contains_key("right")
        || args.contains_key("left_path")
        || args.contains_key("right_path")
    {
        return Err(
            "Invalid params: single-pane tool accepts `input` (or sandboxed path) instead of `left`/`right`"
                .to_owned(),
        );
    }

    let input_inline = optional_string_arg_opt(args, "input")?;
    let file_path_raw = optional_string_arg_opt(args, "file_path")?;
    let dir_path_raw = optional_string_arg_opt(args, "dir_path")?;
    let file_paths_val = args.get("file_paths").filter(|v| !v.is_null());

    let provided_count = usize::from(input_inline.is_some())
        + usize::from(file_path_raw.is_some())
        + usize::from(dir_path_raw.is_some())
        + usize::from(file_paths_val.is_some());
    if provided_count > 1 {
        return Err(
            "Invalid params: `input`, `file_path`, `file_paths`, and `dir_path` are mutually exclusive"
                .to_owned(),
        );
    }

    if let Some(fp_val) = file_paths_val {
        if !tool.accepts_multi_file_manifest() {
            return Err(format!(
                "Invalid params: tool `{}` does not accept `file_paths`",
                tool.id()
            ));
        }
        let Some(arr) = fp_val.as_array() else {
            return Err("Invalid params: `file_paths` must be an array of strings".to_owned());
        };
        if arr.is_empty() {
            return Err("Invalid params: `file_paths` must not be empty".to_owned());
        }
        let mut resolved = Vec::with_capacity(arr.len());
        for item in arr {
            let Some(raw) = item.as_str() else {
                return Err(
                    "Invalid params: every entry in `file_paths` must be a string".to_owned(),
                );
            };
            let path = sandbox.resolve_read_path(raw)?;
            if !path.is_file() {
                return Err(format!(
                    "Invalid params: `file_paths` entry `{raw}` is not a regular file"
                ));
            }
            resolved.push(path);
        }
        return Ok(ToolInput::from_multi_file(resolved));
    }

    if let Some(raw_dir) = dir_path_raw {
        if !tool.accepts_directory() {
            return Err(format!(
                "Invalid params: tool `{}` does not accept `dir_path`",
                tool.id()
            ));
        }
        let path = sandbox.resolve_read_path(raw_dir)?;
        if !path.is_dir() {
            return Err(format!(
                "Invalid params: `dir_path` `{raw_dir}` is not a directory"
            ));
        }
        return Ok(ToolInput::from_directory(path));
    }

    if let Some(raw_file) = file_path_raw {
        let path = sandbox.resolve_read_path(raw_file)?;
        if path.is_dir() {
            if tool.accepts_directory() {
                return Ok(ToolInput::from_directory(path));
            }
            return Err(format!(
                "Invalid params: `file_path` `{raw_file}` points to a directory"
            ));
        }
        return Ok(ToolInput::from_file(path));
    }

    if let Some(s) = input_inline {
        return Ok(ToolInput::from_text(s));
    }

    if tool.accepts_empty_input() {
        Ok(ToolInput::from_text(""))
    } else {
        Err("Invalid params: missing required argument `input`".to_owned())
    }
}

fn finalize_tool_output(
    req_id: Value,
    out: &ToolOutput,
    output_path: Option<&Path>,
    ext_hint: Option<&str>,
    emit_structured: bool,
) -> Value {
    if let Some(target) = output_path {
        let (bytes, mime): (std::borrow::Cow<'_, [u8]>, std::borrow::Cow<'_, str>) =
            if let Some((b, m)) = out.resolved_binary() {
                (b, m)
            } else {
                (
                    std::borrow::Cow::Borrowed(out.text.as_bytes()),
                    std::borrow::Cow::Borrowed("text/plain; charset=utf-8"),
                )
            };
        return match write_atomic_with_summary(target, bytes.as_ref(), mime.as_ref()) {
            Ok(summary) => {
                let text = serde_json::to_string_pretty(&summary).unwrap_or_default();
                let wrapped = ToolOutput::with_structured(text, summary);
                tool_result_ok(req_id, &wrapped, None, emit_structured)
            }
            Err(err) => tool_result_err(req_id, err),
        };
    }
    tool_result_ok(req_id, out, ext_hint, emit_structured)
}

fn handle_tool_call(
    req_id: Value,
    params: &Value,
    registry: &ToolRegistry,
    ctx: &CallContext,
    cancel: &CancellationToken,
    progress_writer: Option<&SharedWriter>,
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

    let progress_token = params
        .get("_meta")
        .and_then(|m| m.get("progressToken"))
        .filter(|v| v.is_string() || v.is_number())
        .cloned();

    let emit_structured = ctx.emit_structured;

    if raw_name == "ferkit_search_tools" {
        return handle_search_tools(req_id, args, registry, ctx, emit_structured);
    }

    if raw_name == "ferkit_describe_tool" {
        return handle_describe_tool(req_id, args, registry, ctx, emit_structured);
    }

    if raw_name == "ferkit_list_recipes" {
        return handle_list_recipes(req_id, args, registry, ctx, emit_structured);
    }

    if raw_name == "ferkit_run" {
        return handle_router_run(
            req_id,
            args,
            registry,
            ctx,
            cancel,
            emit_structured,
            progress_writer,
            progress_token.as_ref(),
        );
    }

    if raw_name == "ferkit_pipeline" {
        return handle_pipeline_call(
            req_id,
            args,
            registry,
            ctx,
            cancel,
            emit_structured,
            progress_writer,
            progress_token.as_ref(),
        );
    }

    if raw_name == "ferkit_detect" {
        return handle_detect_call(req_id, args, registry, ctx, emit_structured);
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

    let mut reserved: Vec<&str> = if tool.is_two_pane() {
        let mut r = vec!["left", "right"];
        if ctx.sandbox.has_read_access() {
            r.push("left_path");
            r.push("right_path");
        }
        r
    } else {
        let mut r = vec!["input"];
        if ctx.sandbox.has_read_access() {
            r.push("file_path");
            if tool.accepts_multi_file_manifest() {
                r.push("file_paths");
            }
            if tool.accepts_directory() {
                r.push("dir_path");
            }
        }
        r
    };
    if ctx.sandbox.has_write_access() {
        reserved.push("output_path");
    }

    let schema = tool.options_schema();
    let opts = match ToolOptions::from_json_object(&schema, args, &reserved) {
        Ok(o) => o,
        Err(err) => return rpc_err(req_id, -32602, format!("Invalid params: {err}")),
    };

    let output_path = match resolve_optional_output_path(args, &ctx.sandbox) {
        Ok(p) => p,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };

    let tool_input = match resolve_tool_input(tool.as_ref(), args, &ctx.sandbox) {
        Ok(inp) => inp,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };

    let start_msg = format!("Running {}", tool.id());
    emit_progress(progress_writer, progress_token.as_ref(), 0, 1, &start_msg);
    let exec_result = tool.execute(&tool_input, &opts, cancel);
    let end_msg = format!("Completed {}", tool.id());
    emit_progress(progress_writer, progress_token.as_ref(), 1, 1, &end_msg);

    let ext_hint = tool.output_extension(&opts);
    match exec_result {
        Ok(out) => finalize_tool_output(
            req_id,
            &out,
            output_path.as_deref(),
            Some(ext_hint),
            emit_structured,
        ),
        Err(err) => tool_result_err(req_id, err.to_string()),
    }
}

fn handle_list_recipes(
    req_id: Value,
    args: &Map<String, Value>,
    registry: &ToolRegistry,
    ctx: &CallContext,
    emit_structured: bool,
) -> Value {
    if let Err(msg) = reject_unknown_keys(args, &[]) {
        return rpc_err(req_id, -32602, msg);
    }
    let recipes = discover_allowed_recipes(
        ctx.recipes_dir.as_deref(),
        ctx.allowed_categories.as_deref(),
        registry,
    );
    let items: Vec<Value> = recipes
        .iter()
        .map(|r| {
            json!({
                "name": r.name,
                "steps": r.steps,
                "step_args": r.step_args,
                "recipe_expr": r.recipe_expr,
                "path": r.path.display().to_string(),
            })
        })
        .collect();
    let structured = Value::Array(items);
    let text = serde_json::to_string_pretty(&structured).unwrap_or_default();
    let out = ToolOutput::with_structured(text, structured);
    tool_result_ok(req_id, &out, None, emit_structured)
}

#[allow(clippy::too_many_arguments)]
fn handle_pipeline_call(
    req_id: Value,
    args: &Map<String, Value>,
    registry: &ToolRegistry,
    ctx: &CallContext,
    cancel: &CancellationToken,
    emit_structured: bool,
    progress_writer: Option<&SharedWriter>,
    progress_token: Option<&Value>,
) -> Value {
    let mut allowed = vec![
        "recipe",
        "recipe_name",
        "input",
        "left",
        "right",
        "overrides",
        "include_trace",
    ];
    if ctx.sandbox.has_read_access() {
        allowed.push("file_path");
        allowed.push("left_path");
        allowed.push("right_path");
    }
    if ctx.sandbox.has_write_access() {
        allowed.push("output_path");
    }
    if let Err(msg) = reject_unknown_keys(args, &allowed) {
        return rpc_err(req_id, -32602, msg);
    }

    let inline_recipe = match optional_string_arg_opt(args, "recipe") {
        Ok(v) => v,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    let recipe_name = match optional_string_arg_opt(args, "recipe_name") {
        Ok(v) => v,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    if inline_recipe.is_some() && recipe_name.is_some() {
        return rpc_err(
            req_id,
            -32602,
            "Invalid params: `recipe` and `recipe_name` are mutually exclusive",
        );
    }

    let recipe_expr = match (inline_recipe, recipe_name) {
        (Some(expr), None) => expr.to_owned(),
        (None, Some(name)) => {
            let recipes = discover_allowed_recipes(
                ctx.recipes_dir.as_deref(),
                ctx.allowed_categories.as_deref(),
                registry,
            );
            match find_recipe_by_name(&recipes, name) {
                Some(r) => r.recipe_expr.clone(),
                None => {
                    let available = recipes
                        .iter()
                        .map(|r| r.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    return rpc_err(
                        req_id,
                        -32602,
                        if available.is_empty() {
                            format!("Unknown project recipe `{name}` (no recipes discovered)")
                        } else {
                            format!("Unknown project recipe `{name}` (available: {available})")
                        },
                    );
                }
            }
        }
        (None, None) => {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: provide either `recipe` or `recipe_name`",
            );
        }
        (Some(_), Some(_)) => unreachable!(),
    };

    let include_trace = match optional_bool_arg(args, "include_trace") {
        Ok(b) => b,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };

    let output_path = match resolve_optional_output_path(args, &ctx.sandbox) {
        Ok(p) => p,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };

    let mut pipeline = match Pipeline::parse(&recipe_expr) {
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

    if let Some(ov_val) = args.get("overrides").filter(|v| !v.is_null()) {
        let Some(ov_map) = ov_val.as_object() else {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: `overrides` must be a JSON object",
            );
        };
        let mut parsed = Vec::with_capacity(ov_map.len());
        for (k, v) in ov_map {
            let val_str = match v {
                Value::String(s) => s.clone(),
                Value::Bool(b) => b.to_string(),
                Value::Number(n) => n.to_string(),
                _ => {
                    return rpc_err(
                        req_id,
                        -32602,
                        format!(
                            "Invalid params: override `{k}` must be a string, number, or boolean"
                        ),
                    );
                }
            };
            let spec = format!("{k}={val_str}");
            match RecipeOverride::parse(&spec) {
                Ok(ov) => parsed.push(ov),
                Err(err) => {
                    return rpc_err(req_id, -32602, format!("Invalid params: {err}"));
                }
            }
        }
        pipeline = match pipeline.with_option_overrides(registry, &parsed) {
            Ok(p) => p,
            Err(err) => return rpc_err(req_id, -32602, format!("Invalid params: {err}")),
        };
    }

    let first_tool = pipeline
        .steps()
        .first()
        .and_then(|step| registry.get(&step.tool_id));

    let initial_input = if let Some(tool) = first_tool.as_deref() {
        match resolve_tool_input(tool, args, &ctx.sandbox) {
            Ok(inp) => inp,
            Err(msg) => return rpc_err(req_id, -32602, msg),
        }
    } else {
        let input = match optional_string_arg(args, "input") {
            Ok(s) => s,
            Err(msg) => return rpc_err(req_id, -32602, msg),
        };
        ToolInput::from_text(input)
    };

    let step_ids: Vec<String> = pipeline.steps().iter().map(|s| s.tool_id.clone()).collect();
    let total_steps = step_ids.len().max(1);

    let rep =
        match pipeline.execute_with_progress(registry, &initial_input, cancel, false, |step_num| {
            let tool_label = step_ids
                .get(step_num.saturating_sub(1))
                .map_or("step", String::as_str);
            let msg = format!("Step {step_num}/{total_steps}: {tool_label}");
            emit_progress(progress_writer, progress_token, step_num, total_steps, &msg);
        }) {
            Ok(rep) => rep,
            Err(err) => return tool_result_err(req_id, err.to_string()),
        };

    if let Some(target) = output_path.as_deref() {
        let (bytes, mime): (std::borrow::Cow<'_, [u8]>, std::borrow::Cow<'_, str>) =
            if let Some((b, m)) = rep.final_output.resolved_binary() {
                (b, m)
            } else {
                (
                    std::borrow::Cow::Borrowed(rep.final_output.text.as_bytes()),
                    std::borrow::Cow::Borrowed("text/plain; charset=utf-8"),
                )
            };
        return match write_atomic_with_summary(target, bytes.as_ref(), mime.as_ref()) {
            Ok(mut summary) => {
                if include_trace {
                    summary["trace"] = json!({
                        "total_duration_us": rep.total_duration_us,
                        "steps": rep.steps,
                    });
                }
                let text = serde_json::to_string_pretty(&summary).unwrap_or_default();
                let wrapped = ToolOutput::with_structured(text, summary);
                tool_result_ok(req_id, &wrapped, None, emit_structured)
            }
            Err(err) => tool_result_err(req_id, err),
        };
    }

    if include_trace {
        let mut out = rep.final_output;
        let base_payload = out
            .structured
            .clone()
            .unwrap_or_else(|| Value::String(out.text.clone()));
        out.structured = Some(json!({
            "output": base_payload,
            "trace": {
                "total_duration_us": rep.total_duration_us,
                "steps": rep.steps,
            }
        }));
        return tool_result_ok(req_id, &out, None, emit_structured);
    }

    tool_result_ok(req_id, &rep.final_output, None, emit_structured)
}

fn handle_detect_call(
    req_id: Value,
    args: &Map<String, Value>,
    registry: &ToolRegistry,
    ctx: &CallContext,
    emit_structured: bool,
) -> Value {
    let mut allowed = vec!["input"];
    if ctx.sandbox.has_read_access() {
        allowed.push("file_path");
    }
    if let Err(msg) = reject_unknown_keys(args, &allowed) {
        return rpc_err(req_id, -32602, msg);
    }

    let input_inline = match optional_string_arg_opt(args, "input") {
        Ok(v) => v,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    let file_path_raw = match optional_string_arg_opt(args, "file_path") {
        Ok(v) => v,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };

    if input_inline.is_some() && file_path_raw.is_some() {
        return rpc_err(
            req_id,
            -32602,
            "Invalid params: `input` and `file_path` are mutually exclusive",
        );
    }

    let raw_matches = match (file_path_raw, input_inline) {
        (Some(raw_path), None) => {
            let path = match ctx.sandbox.resolve_read_path(raw_path) {
                Ok(p) => p,
                Err(msg) => return rpc_err(req_id, -32602, msg),
            };
            match SmartDetector::detect_file(registry, &path) {
                Ok(m) => m,
                Err(err) => return tool_result_err(req_id, err.to_string()),
            }
        }
        (None, Some(text)) => {
            if text.starts_with("data:") && text.contains(";base64,") {
                match BinarySource::from_inline(text) {
                    Ok(BinarySource::Bytes(bytes)) => SmartDetector::detect_bytes(registry, &bytes),
                    Ok(BinarySource::File(path)) => {
                        match SmartDetector::detect_file(registry, &path) {
                            Ok(m) => m,
                            Err(err) => return tool_result_err(req_id, err.to_string()),
                        }
                    }
                    Err(err) => return tool_result_err(req_id, err.to_string()),
                }
            } else {
                SmartDetector::detect(registry, text)
            }
        }
        (None, None) => {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: missing required argument `input`",
            );
        }
        (Some(_), Some(_)) => unreachable!(),
    };

    let matches: Vec<_> = raw_matches
        .into_iter()
        .filter(|m| ctx.category_allowed(m.category))
        .collect();
    let structured = serde_json::to_value(&matches).unwrap_or(Value::Null);
    let text = serde_json::to_string_pretty(&structured).unwrap_or_default();
    let out = ToolOutput::with_structured(text, structured);
    tool_result_ok(req_id, &out, None, emit_structured)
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

    let supports_file_path = ctx.sandbox.has_read_access();
    let items: Vec<Value> = candidates
        .iter()
        .map(|t| {
            json!({
                "id": t.id(),
                "name": t.name(),
                "summary": t.summary(),
                "category": t.category().slug(),
                "aliases": t.aliases(),
                "is_two_pane": t.is_two_pane(),
                "accepts_empty_input": t.accepts_empty_input(),
                "accepts_binary_pair": t.accepts_binary_pair(),
                "accepts_directory": t.accepts_directory(),
                "accepts_multi_file_manifest": t.accepts_multi_file_manifest(),
                "supports_file_path": supports_file_path,
            })
        })
        .collect();
    let structured = Value::Array(items);
    let text = serde_json::to_string_pretty(&structured).unwrap_or_default();
    let out = ToolOutput::with_structured(text, structured);
    tool_result_ok(req_id, &out, None, emit_structured)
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
        "inputSchema": build_tool_input_schema(tool.as_ref(), &ctx.sandbox),
        "options": options_detail,
    });
    let text = serde_json::to_string_pretty(&structured).unwrap_or_default();
    let out = ToolOutput::with_structured(text, structured);
    tool_result_ok(req_id, &out, None, emit_structured)
}

#[allow(clippy::too_many_arguments)]
fn handle_router_run(
    req_id: Value,
    args: &Map<String, Value>,
    registry: &ToolRegistry,
    ctx: &CallContext,
    cancel: &CancellationToken,
    emit_structured: bool,
    progress_writer: Option<&SharedWriter>,
    progress_token: Option<&Value>,
) -> Value {
    let mut allowed = vec!["tool", "input", "left", "right", "options"];
    if ctx.sandbox.has_read_access() {
        allowed.push("file_path");
        allowed.push("file_paths");
        allowed.push("dir_path");
        allowed.push("left_path");
        allowed.push("right_path");
    }
    if ctx.sandbox.has_write_access() {
        allowed.push("output_path");
    }
    if let Err(msg) = reject_unknown_keys(args, &allowed) {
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

    let output_path = match resolve_optional_output_path(args, &ctx.sandbox) {
        Ok(p) => p,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };

    let tool_input = match resolve_tool_input(tool.as_ref(), args, &ctx.sandbox) {
        Ok(inp) => inp,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };

    let schema = tool.options_schema();
    let opts = match ToolOptions::from_json_object(&schema, opt_map, &[]) {
        Ok(o) => o,
        Err(err) => return rpc_err(req_id, -32602, format!("Invalid params: {err}")),
    };

    let start_msg = format!("Running {}", tool.id());
    emit_progress(progress_writer, progress_token, 0, 1, &start_msg);
    let exec_result = tool.execute(&tool_input, &opts, cancel);
    let end_msg = format!("Completed {}", tool.id());
    emit_progress(progress_writer, progress_token, 1, 1, &end_msg);

    let ext_hint = tool.output_extension(&opts);
    match exec_result {
        Ok(out) => finalize_tool_output(
            req_id,
            &out,
            output_path.as_deref(),
            Some(ext_hint),
            emit_structured,
        ),
        Err(err) => tool_result_err(req_id, err.to_string()),
    }
}

fn mime_to_extension(mime: &str) -> &'static str {
    let base = mime.split(';').next().unwrap_or(mime).trim();
    match base {
        "application/pdf" => "pdf",
        "application/zip" => "zip",
        "application/x-tar" => "tar",
        "application/gzip" | "application/x-gzip" => "gz",
        "application/zstd" => "zst",
        "application/x-brotli" | "application/brotli" => "br",
        "text/csv" => "csv",
        "application/vnd.apache.parquet" | "application/x-parquet" => "parquet",
        "image/svg+xml" => "svg",
        "image/x-icon" | "image/vnd.microsoft.icon" => "ico",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => "xlsx",
        "application/vnd.oasis.opendocument.spreadsheet" => "ods",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "docx",
        "application/json" => "json",
        "text/plain" => "txt",
        _ => "bin",
    }
}

fn tool_result_ok(
    req_id: Value,
    out: &ToolOutput,
    ext_hint: Option<&str>,
    emit_structured: bool,
) -> Value {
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
        let ext = ext_hint
            .map(str::trim)
            .filter(|e| !e.is_empty() && *e != "bin" && *e != "txt")
            .unwrap_or_else(|| mime_to_extension(&file.mime));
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
        assert_eq!(tools.len(), ferkit_core::FULL_TOOL_COUNT + 3);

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
        let custom_bin = ToolOutput::text("summary")
            .with_binary(b"hello-bin".to_vec(), "application/octet-stream");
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
}
