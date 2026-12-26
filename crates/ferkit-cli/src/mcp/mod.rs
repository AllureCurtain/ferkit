//! Zero-overhead Model Context Protocol (MCP) JSON-RPC 2.0 server over `stdio` and local Streamable HTTP.
//!
//! Exposes every atomic tool registered in `ferkit-core` (plus `ferkit_pipeline`, `ferkit_detect`,
//! and `ferkit_list_recipes`) to AI Coding Agents (Claude Code, Cursor, Codex, Windsurf, etc.)
//! via `ferkit mcp`.

mod config_gen;
mod handlers;
mod http;
mod io;
mod sandbox;
mod schema;
mod session;
mod stdio;
#[cfg(test)]
mod tests;

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Result;
use ferkit_core::{ToolCategory, ToolRegistry};
#[cfg(test)]
use serde_json::Value;

#[allow(unused_imports)]
pub use config_gen::{render_client_config, render_client_config_with_options};
#[allow(unused_imports)]
pub use http::{
    bind_http_listener, is_allowed_origin, serve_http_listener, validate_loopback_bind,
};
#[allow(unused_imports)]
pub use sandbox::PathSandbox;
#[allow(unused_imports)]
pub use session::McpSession;
#[allow(unused_imports)]
pub use stdio::{run_stdio_server, run_stdio_with_io};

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

/// Unified entry point launching either the local Streamable HTTP MCP server (`--http`) or
/// the line-delimited stdio MCP server.
pub fn run_server(registry: &ToolRegistry, config: &McpServerConfig) -> Result<()> {
    if config.http_bind.is_some() {
        http::run_http_server(registry, config)
    } else {
        let stdin = std::io::stdin();
        let writer: Box<dyn Write + Send> = Box::new(std::io::stdout());
        run_stdio_with_io(registry, config, stdin.lock(), writer)
    }
}

/// Stateless helper processing a single JSON-RPC 2.0 message (returns `None` for notifications).
#[cfg(test)]
pub fn handle_rpc_message(req: &Value, registry: &ToolRegistry) -> Option<Value> {
    let mut session = McpSession::new();
    session.handle_message(req, registry)
}
