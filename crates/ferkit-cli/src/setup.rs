//! One-command AI Coding Agent setup (`ferkit setup`): installs MCP Router config,
//! bundled FerKit Agent Skill (`SKILL.md`), and optional safety hooks.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::{json, Value};

const EMBEDDED_SKILL_MD: &str = include_str!("../../../skills/ferkit/SKILL.md");

#[derive(Debug, Clone, Serialize)]
struct PlannedAction {
    kind: &'static str,
    path: PathBuf,
    description: String,
}

/// Parameters for [`run_setup`].
pub struct SetupRequest<'a> {
    pub client: &'a str,
    pub project_dir: &'a Path,
    pub with_hooks: bool,
    pub allow_dirs: &'a [PathBuf],
    pub allow_write_dirs: &'a [PathBuf],
    pub recipes_dir: Option<&'a Path>,
    pub dry_run: bool,
    pub output_json: bool,
}

/// Configures FerKit MCP Router, Agent Skill, and optional hooks for `claude-code`, `cursor`,
/// `codex`, or `claude-desktop`.
///
/// Honors `dry_run` strictly: writes zero files when `dry_run` is `true`.
pub fn run_setup(req: &SetupRequest<'_>) -> Result<()> {
    let &SetupRequest {
        client,
        project_dir,
        with_hooks,
        allow_dirs,
        allow_write_dirs,
        recipes_dir,
        dry_run,
        output_json,
    } = req;
    let exe = resolve_ferkit_command();
    let mcp_args = build_router_mcp_args(allow_dirs, allow_write_dirs, recipes_dir);

    let mut actions: Vec<PlannedAction> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut snippet: Option<String> = None;

    match client {
        "claude-code" => {
            let mcp_path = project_dir.join(".mcp.json");
            let mcp_content = merge_json_mcp_config(&mcp_path, &exe, &mcp_args)?;
            apply_file_if_enabled(&mcp_path, &mcp_content, dry_run)?;
            actions.push(PlannedAction {
                kind: "mcp-config",
                path: mcp_path,
                description: "merge FerKit MCP router config into .mcp.json".to_owned(),
            });

            let skill_path = project_dir
                .join(".claude")
                .join("skills")
                .join("ferkit")
                .join("SKILL.md");
            apply_file_if_enabled(&skill_path, EMBEDDED_SKILL_MD, dry_run)?;
            actions.push(PlannedAction {
                kind: "skill",
                path: skill_path,
                description: "write bundled FerKit SKILL.md for Claude Code".to_owned(),
            });
        }
        "cursor" => {
            let mcp_path = project_dir.join(".cursor").join("mcp.json");
            let mcp_content = merge_json_mcp_config(&mcp_path, &exe, &mcp_args)?;
            apply_file_if_enabled(&mcp_path, &mcp_content, dry_run)?;
            actions.push(PlannedAction {
                kind: "mcp-config",
                path: mcp_path,
                description: "merge FerKit MCP router config into .cursor/mcp.json".to_owned(),
            });

            let skill_path = project_dir
                .join(".cursor")
                .join("skills")
                .join("ferkit")
                .join("SKILL.md");
            apply_file_if_enabled(&skill_path, EMBEDDED_SKILL_MD, dry_run)?;
            actions.push(PlannedAction {
                kind: "skill",
                path: skill_path,
                description: "write bundled FerKit SKILL.md for Cursor".to_owned(),
            });
        }
        "codex" => {
            let mcp_path = project_dir.join(".codex").join("config.toml");
            let mcp_content = merge_codex_toml_config(&mcp_path, &exe, &mcp_args)?;
            apply_file_if_enabled(&mcp_path, &mcp_content, dry_run)?;
            actions.push(PlannedAction {
                kind: "mcp-config",
                path: mcp_path,
                description: "merge [mcp_servers.ferkit] router config into .codex/config.toml"
                    .to_owned(),
            });

            let skill_path = project_dir
                .join(".codex")
                .join("skills")
                .join("ferkit")
                .join("SKILL.md");
            apply_file_if_enabled(&skill_path, EMBEDDED_SKILL_MD, dry_run)?;
            actions.push(PlannedAction {
                kind: "skill",
                path: skill_path,
                description: "write bundled FerKit SKILL.md for Codex".to_owned(),
            });
        }
        "claude-desktop" => {
            let doc = json!({
                "mcpServers": {
                    "ferkit": {
                        "command": exe,
                        "args": mcp_args,
                    }
                }
            });
            snippet = Some(serde_json::to_string_pretty(&doc)?);
            notes.push(
                "Paste this snippet into your Claude Desktop `claude_desktop_config.json`."
                    .to_owned(),
            );
        }
        other => anyhow::bail!(
            "unsupported setup client `{other}` (valid: claude-code, cursor, codex, claude-desktop)"
        ),
    }

    if with_hooks {
        match client {
            "claude-code" | "cursor" => {
                if output_json {
                    let (hook_path, desc) =
                        crate::hooks::install_hook_inner(client, project_dir, dry_run)?;
                    actions.push(PlannedAction {
                        kind: "hooks",
                        path: hook_path,
                        description: desc.to_owned(),
                    });
                } else {
                    crate::hooks::run_install_hook(client, project_dir, dry_run, false)?;
                }
            }
            _ => {
                notes.push(format!(
                    "Client `{client}` does not have native PreToolUse hooks; use `ferkit hook install --client git-pre-commit` for Git commit protection."
                ));
            }
        }
    }

    if output_json {
        let payload = json!({
            "ok": true,
            "client": client,
            "dry_run": dry_run,
            "actions": actions,
            "snippet": snippet,
            "notes": notes,
        });
        writeln!(
            io::stdout().lock(),
            "{}",
            serde_json::to_string_pretty(&payload)?
        )?;
        return Ok(());
    }

    let mut out = io::stdout().lock();
    let prefix = if dry_run { "[dry-run] Would " } else { "" };
    for act in &actions {
        writeln!(
            out,
            "{prefix}{} -> `{}`",
            act.description,
            act.path.display()
        )?;
    }
    if let Some(ref snip) = snippet {
        writeln!(out, "{snip}")?;
    }
    for note in &notes {
        writeln!(out, "Note: {note}")?;
    }

    Ok(())
}

fn resolve_ferkit_command() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.into_os_string().into_string().ok())
        .unwrap_or_else(|| "ferkit".to_owned())
}

fn build_router_mcp_args(
    allow_dirs: &[PathBuf],
    allow_write_dirs: &[PathBuf],
    recipes_dir: Option<&Path>,
) -> Vec<String> {
    let mut args = vec!["mcp".to_owned(), "--mode".to_owned(), "router".to_owned()];
    for dir in allow_dirs {
        args.push("--allow-dir".to_owned());
        args.push(dir.display().to_string());
    }
    for dir in allow_write_dirs {
        args.push("--allow-write-dir".to_owned());
        args.push(dir.display().to_string());
    }
    if let Some(rdir) = recipes_dir {
        args.push("--recipes-dir".to_owned());
        args.push(rdir.display().to_string());
    }
    args
}

fn apply_file_if_enabled(path: &Path, content: &str, dry_run: bool) -> Result<()> {
    if dry_run {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create directory `{}`", parent.display()))?;
    }
    fs::write(path, content.as_bytes())
        .with_context(|| format!("failed to write `{}`", path.display()))
}

fn merge_json_mcp_config(path: &Path, exe: &str, args: &[String]) -> Result<String> {
    let mut root: Value = if path.exists() {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read `{}`", path.display()))?;
        if raw.trim().is_empty() {
            json!({})
        } else {
            let parsed: Value = serde_json::from_str(&raw)
                .with_context(|| format!("existing `{}` is not valid JSON", path.display()))?;
            if !parsed.is_object() {
                anyhow::bail!("existing `{}` must be a JSON object", path.display());
            }
            parsed
        }
    } else {
        json!({})
    };

    let root_obj = root
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("MCP config root must be a JSON object"))?;
    let servers = root_obj
        .entry("mcpServers".to_owned())
        .or_insert_with(|| json!({}));
    if !servers.is_object() {
        *servers = json!({});
    }
    if let Some(servers_obj) = servers.as_object_mut() {
        servers_obj.insert(
            "ferkit".to_owned(),
            json!({
                "command": exe,
                "args": args,
            }),
        );
    }

    Ok(format!("{}\n", serde_json::to_string_pretty(&root)?))
}

fn merge_codex_toml_config(path: &Path, exe: &str, args: &[String]) -> Result<String> {
    let section_header = "[mcp_servers.ferkit]";
    let rendered_section = format!(
        "{section_header}\ncommand = {}\nargs = {}\n",
        serde_json::to_string(exe)?,
        serde_json::to_string(args)?
    );

    if !path.exists() {
        return Ok(rendered_section);
    }

    let existing =
        fs::read_to_string(path).with_context(|| format!("failed to read `{}`", path.display()))?;

    let mut out_lines: Vec<String> = Vec::new();
    let mut skipping_ferkit_section = false;
    let mut replaced = false;

    for line in existing.lines() {
        let trimmed = line.trim();
        if trimmed == section_header {
            skipping_ferkit_section = true;
            if !replaced {
                out_lines.push(rendered_section.trim_end_matches('\n').to_owned());
                replaced = true;
            }
            continue;
        }
        if skipping_ferkit_section {
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                skipping_ferkit_section = false;
            } else {
                continue;
            }
        }
        out_lines.push(line.to_owned());
    }

    if !replaced {
        if !out_lines.is_empty() && !out_lines.last().is_some_and(|l| l.trim().is_empty()) {
            out_lines.push(String::new());
        }
        out_lines.push(rendered_section.trim_end_matches('\n').to_owned());
    }

    let mut joined = out_lines.join("\n");
    if !joined.ends_with('\n') {
        joined.push('\n');
    }
    Ok(joined)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn embedded_skill_md_is_non_empty() {
        assert!(EMBEDDED_SKILL_MD.contains("name: ferkit"));
        assert!(EMBEDDED_SKILL_MD.contains("ferkit_run"));
    }

    #[test]
    fn setup_claude_code_dry_run_writes_nothing_and_apply_merges_existing_mcp() {
        let tmp = TempDir::new().unwrap();

        // Dry run must create zero files.
        run_setup(&SetupRequest {
            client: "claude-code",
            project_dir: tmp.path(),
            with_hooks: true,
            allow_dirs: &[PathBuf::from("./fixtures")],
            allow_write_dirs: &[PathBuf::from("./tmp")],
            recipes_dir: Some(Path::new(".")),
            dry_run: true,
            output_json: true,
        })
        .unwrap();
        assert!(!tmp.path().join(".mcp.json").exists());
        assert!(!tmp.path().join(".claude/skills/ferkit/SKILL.md").exists());
        assert!(!tmp.path().join(".claude/settings.local.json").exists());

        // Seed existing MCP server and verify merge preserves it.
        fs::write(
            tmp.path().join(".mcp.json"),
            r#"{"mcpServers":{"other":{"command":"other-bin","args":[]}}}"#,
        )
        .unwrap();

        run_setup(&SetupRequest {
            client: "claude-code",
            project_dir: tmp.path(),
            with_hooks: true,
            allow_dirs: &[PathBuf::from("./fixtures")],
            allow_write_dirs: &[],
            recipes_dir: None,
            dry_run: false,
            output_json: true,
        })
        .unwrap();

        let mcp: Value =
            serde_json::from_str(&fs::read_to_string(tmp.path().join(".mcp.json")).unwrap())
                .unwrap();
        assert!(mcp["mcpServers"]["other"].is_object());
        assert_eq!(mcp["mcpServers"]["ferkit"]["args"][0], json!("mcp"));
        assert_eq!(mcp["mcpServers"]["ferkit"]["args"][1], json!("--mode"));
        assert_eq!(mcp["mcpServers"]["ferkit"]["args"][2], json!("router"));

        assert!(tmp.path().join(".claude/skills/ferkit/SKILL.md").is_file());
        assert!(tmp.path().join(".claude/settings.local.json").is_file());
    }

    #[test]
    fn setup_codex_merges_toml_idempotently_and_preserves_other_sections() {
        let tmp = TempDir::new().unwrap();
        let codex_cfg = tmp.path().join(".codex/config.toml");
        fs::create_dir_all(codex_cfg.parent().unwrap()).unwrap();
        fs::write(
            &codex_cfg,
            "[model]\nname = \"o3\"\n\n[mcp_servers.other]\ncommand = \"other\"\nargs = []\n",
        )
        .unwrap();

        let req = SetupRequest {
            client: "codex",
            project_dir: tmp.path(),
            with_hooks: false,
            allow_dirs: &[],
            allow_write_dirs: &[],
            recipes_dir: None,
            dry_run: false,
            output_json: true,
        };
        run_setup(&req).unwrap();
        run_setup(&req).unwrap();

        let text = fs::read_to_string(&codex_cfg).unwrap();
        assert!(text.contains("[model]"));
        assert!(text.contains("[mcp_servers.other]"));
        assert_eq!(text.matches("[mcp_servers.ferkit]").count(), 1);
        assert!(tmp.path().join(".codex/skills/ferkit/SKILL.md").is_file());
    }

    #[test]
    fn setup_rejects_unknown_client_and_supports_claude_desktop_snippet() {
        let tmp = TempDir::new().unwrap();
        assert!(run_setup(&SetupRequest {
            client: "unknown-ide",
            project_dir: tmp.path(),
            with_hooks: false,
            allow_dirs: &[],
            allow_write_dirs: &[],
            recipes_dir: None,
            dry_run: true,
            output_json: true,
        })
        .is_err());
        run_setup(&SetupRequest {
            client: "claude-desktop",
            project_dir: tmp.path(),
            with_hooks: false,
            allow_dirs: &[],
            allow_write_dirs: &[],
            recipes_dir: None,
            dry_run: false,
            output_json: true,
        })
        .unwrap();
        assert!(!tmp.path().join(".mcp.json").exists());
    }
}
