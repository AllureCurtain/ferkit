use anyhow::Result;
use ferkit_core::ToolCategory;
use serde_json::json;

use super::{ClientConfigOptions, McpMode, McpProfile};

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
