//! AI Coding Agent & Git safety hooks (`ferkit hook check-tool-use|check-prompt|pre-commit|install`).
//!
//! Prevents raw credentials, private keys, sensitive files (`.env`, `.har`, `.pem`), and invisible
//! Unicode/bidi trojan characters from leaking into LLM contexts or Git commits.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use ferkit_core::{
    AirlockOptions, AirlockVault, CancellationToken, ToolInput, ToolOptions, ToolRegistry,
};
use serde_json::{json, Value};

/// Standard non-zero exit code returned by FerKit gate/audit commands when findings are detected.
pub const GATE_EXIT_CODE: u8 = 3;

const MAX_TOOL_USE_INSPECT_BYTES: u64 = 512 * 1024;
const MAX_PRE_COMMIT_FILE_BYTES: u64 = 2 * 1024 * 1024;

/// Pure evaluation outcome for AI client hook checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookVerdict {
    Allow,
    Block { reason: String, payload: Value },
}

/// Returns `true` when `path` has a filename commonly containing secrets or credentials.
///
/// Matches `.env`, `.env.*` (excluding `.env.example`, `.env.sample`, `.env.template`, `.env.dist`),
/// `*.har`, `*.pem`, `*.key`, `*.p12`, `*.pfx`, `id_rsa`, `id_ed25519`, `*credentials*.json`, and
/// `*secret*.{json,yaml,yml,toml}`.
pub fn is_sensitive_filename(path: &Path) -> bool {
    let Some(name_os) = path.file_name() else {
        return false;
    };
    let name = name_os.to_string_lossy();
    let lower = name.to_ascii_lowercase();

    if lower == ".env" {
        return true;
    }
    if lower.starts_with(".env.") {
        return !matches!(
            lower.as_str(),
            ".env.example" | ".env.sample" | ".env.template" | ".env.dist"
        );
    }

    if matches!(lower.as_str(), "id_rsa" | "id_ed25519") {
        return true;
    }

    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        let ext_lower = ext.to_ascii_lowercase();
        if matches!(ext_lower.as_str(), "har" | "pem" | "key" | "p12" | "pfx") {
            return true;
        }
        if ext_lower == "json" && lower.contains("credentials") {
            return true;
        }
        if matches!(ext_lower.as_str(), "json" | "yaml" | "yml" | "toml")
            && lower.contains("secret")
        {
            return true;
        }
    }

    false
}

/// Evaluates a Claude Code / Cursor `PreToolUse` JSON hook payload without performing stdout I/O.
pub fn evaluate_tool_use_hook(stdin_json: &str) -> Result<HookVerdict> {
    let trimmed = stdin_json.trim();
    if trimmed.is_empty() {
        return Ok(HookVerdict::Allow);
    }

    let root: Value =
        serde_json::from_str(trimmed).context("invalid JSON payload for PreToolUse hook")?;
    let input_obj = root
        .get("tool_input")
        .or_else(|| root.get("input"))
        .unwrap_or(&root);

    let mut candidate_paths: Vec<PathBuf> = Vec::new();
    for field in ["file_path", "path", "target_file", "File", "Path"] {
        if let Some(val) = input_obj.get(field).and_then(Value::as_str) {
            let p = val.trim();
            if !p.is_empty() {
                candidate_paths.push(PathBuf::from(p));
            }
        }
    }

    // Also inspect shell command tokens for sensitive filenames.
    for cmd_field in ["command", "cmd"] {
        if let Some(cmd_str) = input_obj.get(cmd_field).and_then(Value::as_str) {
            for token in extract_command_path_tokens(cmd_str) {
                let path = PathBuf::from(token);
                if is_sensitive_filename(&path) {
                    return Ok(build_tool_use_block(
                        &path,
                        &format!(
                            "Blocked command referencing sensitive file `{}`.",
                            path.display()
                        ),
                    ));
                }
                if path.is_file() {
                    candidate_paths.push(path);
                }
            }
        }
    }

    for path in candidate_paths {
        if is_sensitive_filename(&path) {
            return Ok(build_tool_use_block(
                &path,
                &format!(
                    "Blocked direct access to sensitive file `{}`.",
                    path.display()
                ),
            ));
        }

        if let Some(reason) = inspect_file_for_secrets(&path) {
            return Ok(build_tool_use_block(&path, &reason));
        }
    }

    Ok(HookVerdict::Allow)
}

/// Runs the `PreToolUse` hook, writing a Claude Code / Cursor compatible deny JSON payload to
/// stdout when blocked and returning exit code `0`.
pub fn run_check_tool_use(stdin_json: &str) -> Result<u8> {
    match evaluate_tool_use_hook(stdin_json)? {
        HookVerdict::Allow => Ok(0),
        HookVerdict::Block { payload, .. } => {
            writeln!(io::stdout().lock(), "{}", serde_json::to_string(&payload)?)?;
            Ok(0)
        }
    }
}

/// Evaluates a `UserPromptSubmit` / `beforeSubmitPrompt` hook payload for raw secret leaks.
pub fn evaluate_prompt_hook(stdin_json: &str) -> Result<HookVerdict> {
    let trimmed = stdin_json.trim();
    if trimmed.is_empty() {
        return Ok(HookVerdict::Allow);
    }

    let root: Value =
        serde_json::from_str(trimmed).context("invalid JSON payload for prompt hook")?;
    let prompt_text = root
        .get("prompt")
        .or_else(|| root.get("message"))
        .or_else(|| root.get("user_prompt"))
        .or_else(|| root.get("text"))
        .and_then(Value::as_str)
        .unwrap_or_default();

    if prompt_text.trim().is_empty() {
        return Ok(HookVerdict::Allow);
    }

    let mut vault = AirlockVault::new();
    let report = vault
        .seal_text(
            prompt_text,
            &AirlockOptions::default(),
            &CancellationToken::new(),
        )
        .map_err(|e| anyhow::anyhow!("prompt secret scan failed: {e}"))?;

    if report.total_replacements == 0 {
        return Ok(HookVerdict::Allow);
    }

    let rules: Vec<&str> = report
        .replacements
        .iter()
        .map(|r| r.rule_id.as_str())
        .collect();
    let reason = format!(
        "FerKit Airlock blocked prompt containing {} potential secret(s) [{}]. Seal sensitive text locally first with `ferkit airlock seal` or MCP `ferkit_airlock_seal`.",
        report.total_replacements,
        rules.join(", ")
    );
    let payload = json!({
        "decision": "block",
        "reason": reason,
    });
    Ok(HookVerdict::Block { reason, payload })
}

/// Runs the prompt safety hook, emitting `{"decision":"block","reason":"..."}` on leak.
pub fn run_check_prompt(stdin_json: &str) -> Result<u8> {
    match evaluate_prompt_hook(stdin_json)? {
        HookVerdict::Allow => Ok(0),
        HookVerdict::Block { payload, .. } => {
            writeln!(io::stdout().lock(), "{}", serde_json::to_string(&payload)?)?;
            Ok(0)
        }
    }
}

/// Scans staged Git files (or explicit `paths`) for secrets and invisible bidi/zero-width
/// characters. Returns `0` when clean or [`GATE_EXIT_CODE`] (`3`) when findings are present.
pub fn run_pre_commit(paths: &[PathBuf], output_json: bool) -> Result<u8> {
    let target_paths = if paths.is_empty() {
        staged_git_files()?
    } else {
        paths.to_vec()
    };

    let registry = ToolRegistry::with_builtin_tools();
    let secret_tool = registry
        .get("secret-scan")
        .ok_or_else(|| anyhow::anyhow!("built-in `secret-scan` tool is unavailable"))?;
    let secret_opts = ToolOptions::from_pairs(&secret_tool.options_schema(), [("mode", "json")])
        .map_err(|e| anyhow::anyhow!("failed to configure secret-scan options: {e}"))?;

    let mut findings: Vec<Value> = Vec::new();
    let mut scanned_files = 0usize;

    for path in &target_paths {
        if !path.is_file() {
            continue;
        }
        let Ok(meta) = fs::metadata(path) else {
            continue;
        };
        if meta.len() == 0 || meta.len() > MAX_PRE_COMMIT_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = fs::read(path) else {
            continue;
        };
        if bytes.contains(&0) {
            continue;
        }
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }

        scanned_files += 1;
        let display_path = path.display().to_string();

        // 1. Secret scan via ferkit-core `secret-scan`.
        let input = ToolInput::from_text(text.as_str());
        if let Ok(out) = secret_tool.execute(&input, &secret_opts, &CancellationToken::new()) {
            if let Some(arr) = out
                .structured
                .as_ref()
                .and_then(|v| v.get("findings"))
                .and_then(Value::as_array)
            {
                for item in arr {
                    findings.push(json!({
                        "file": display_path,
                        "kind": "secret",
                        "line": item.get("line").and_then(Value::as_u64).unwrap_or(1),
                        "column": item.get("column").and_then(Value::as_u64).unwrap_or(1),
                        "severity": item.get("severity").and_then(Value::as_str).unwrap_or("HIGH"),
                        "rule": item.get("rule").and_then(Value::as_str).unwrap_or("secret"),
                        "label": item.get("label").and_then(Value::as_str).unwrap_or("Secret"),
                        "masked_match": item.get("masked_match").and_then(Value::as_str).unwrap_or("***"),
                    }));
                }
            }
        }

        // 2. Invisible bidi / zero-width character check.
        for inv in find_invisible_chars(&text) {
            findings.push(json!({
                "file": display_path,
                "kind": "invisible-unicode",
                "line": inv.line,
                "column": inv.column,
                "severity": "HIGH",
                "rule": "invisible-bidi-char",
                "label": format!("Invisible/Bidi Unicode U+{:04X}", inv.codepoint),
                "masked_match": format!("U+{:04X}", inv.codepoint),
            }));
        }
    }

    let clean = findings.is_empty();
    if output_json {
        let payload = json!({
            "ok": clean,
            "scanned_files": scanned_files,
            "total_findings": findings.len(),
            "findings": findings,
        });
        writeln!(
            io::stdout().lock(),
            "{}",
            serde_json::to_string_pretty(&payload)?
        )?;
    } else if clean {
        writeln!(
            io::stdout().lock(),
            "FerKit pre-commit: clean ({scanned_files} file(s) scanned)."
        )?;
    } else {
        let mut out = io::stdout().lock();
        writeln!(
            out,
            "FerKit pre-commit: found {} issue(s) across {scanned_files} file(s):",
            findings.len()
        )?;
        for f in &findings {
            writeln!(
                out,
                "  [{}] {}:{}:{} {} ({}) {}",
                f.get("severity").and_then(Value::as_str).unwrap_or("HIGH"),
                f.get("file").and_then(Value::as_str).unwrap_or(""),
                f.get("line").and_then(Value::as_u64).unwrap_or(1),
                f.get("column").and_then(Value::as_u64).unwrap_or(1),
                f.get("label").and_then(Value::as_str).unwrap_or(""),
                f.get("rule").and_then(Value::as_str).unwrap_or(""),
                f.get("masked_match").and_then(Value::as_str).unwrap_or(""),
            )?;
        }
    }

    Ok(if clean { 0 } else { GATE_EXIT_CODE })
}

/// Internal hook installer returning `(target_path, action_description)` without writing to stdout.
pub(crate) fn install_hook_inner(
    client: &str,
    project_dir: &Path,
    dry_run: bool,
) -> Result<(PathBuf, &'static str)> {
    let (target_path, action_desc, rendered_content, make_executable) = match client {
        "claude-code" => {
            let path = project_dir.join(".claude").join("settings.local.json");
            let updated = build_claude_code_hooks_json(&path)?;
            (
                path,
                "merge Claude Code PreToolUse + UserPromptSubmit hooks",
                updated,
                false,
            )
        }
        "cursor" => {
            let path = project_dir.join(".cursor").join("hooks.json");
            let updated = build_cursor_hooks_json(&path)?;
            (
                path,
                "merge Cursor beforeReadFile + beforeShellExecution + beforeSubmitPrompt hooks",
                updated,
                false,
            )
        }
        "git-pre-commit" => {
            let path = project_dir.join(".git").join("hooks").join("pre-commit");
            let updated = build_git_pre_commit_script(&path)?;
            (
                path,
                "install Git pre-commit secret & invisible-char gate",
                updated,
                true,
            )
        }
        other => anyhow::bail!(
            "unsupported hook client `{other}` (valid: claude-code, cursor, git-pre-commit)"
        ),
    };

    if !dry_run {
        if let Some(parent) = target_path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create directory `{}`", parent.display()))?;
        }
        fs::write(&target_path, rendered_content.as_bytes())
            .with_context(|| format!("failed to write hook config `{}`", target_path.display()))?;
        if make_executable {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&target_path, fs::Permissions::from_mode(0o755)).with_context(
                    || {
                        format!(
                            "failed to set executable permissions on `{}`",
                            target_path.display()
                        )
                    },
                )?;
            }
        }
    }

    Ok((target_path, action_desc))
}

/// Idempotently installs FerKit safety hooks for `claude-code`, `cursor`, or `git-pre-commit`.
pub fn run_install_hook(
    client: &str,
    project_dir: &Path,
    dry_run: bool,
    output_json: bool,
) -> Result<()> {
    let (target_path, action_desc) = install_hook_inner(client, project_dir, dry_run)?;

    if output_json {
        let payload = json!({
            "ok": true,
            "client": client,
            "dry_run": dry_run,
            "path": target_path,
            "action": action_desc,
        });
        writeln!(
            io::stdout().lock(),
            "{}",
            serde_json::to_string_pretty(&payload)?
        )?;
    } else if dry_run {
        writeln!(
            io::stdout().lock(),
            "[dry-run] Would {action_desc} at `{}`",
            target_path.display()
        )?;
    } else {
        writeln!(
            io::stdout().lock(),
            "Installed `{client}` hooks at `{}` ({action_desc}).",
            target_path.display()
        )?;
    }

    Ok(())
}

fn build_tool_use_block(path: &Path, headline: &str) -> HookVerdict {
    let reason = format!(
        "{headline} Use MCP `ferkit_airlock_seal` or run `ferkit airlock seal -f {}` to redact secrets locally before reading.",
        path.display()
    );
    let payload = json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": reason,
        },
        "decision": "block",
        "reason": reason,
    });
    HookVerdict::Block { reason, payload }
}

fn inspect_file_for_secrets(path: &Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let meta = fs::metadata(path).ok()?;
    if meta.len() == 0 || meta.len() > MAX_TOOL_USE_INSPECT_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    let text = String::from_utf8(bytes).ok()?;
    let mut vault = AirlockVault::new();
    let report = vault
        .seal_text(&text, &AirlockOptions::default(), &CancellationToken::new())
        .ok()?;
    if report.total_replacements == 0 {
        return None;
    }
    let rules: Vec<&str> = report
        .replacements
        .iter()
        .map(|r| r.rule_id.as_str())
        .collect();
    Some(format!(
        "Blocked direct access to `{}` containing {} detected secret(s) [{}].",
        path.display(),
        report.total_replacements,
        rules.join(", ")
    ))
}

fn extract_command_path_tokens(cmd: &str) -> Vec<&str> {
    cmd.split(|c: char| {
        c.is_whitespace() || matches!(c, ';' | '|' | '&' | '<' | '>' | '(' | ')' | '`')
    })
    .filter_map(|raw| {
        let trimmed = raw.trim_matches(|c| matches!(c, '\'' | '"'));
        if trimmed.is_empty() || trimmed.starts_with('-') {
            return None;
        }
        // Handle `--file=.env` or `ENV_FILE=.env` style assignments.
        if let Some((_, rhs)) = trimmed.split_once('=') {
            let rhs = rhs.trim_matches(|c| matches!(c, '\'' | '"'));
            if !rhs.is_empty() {
                return Some(rhs);
            }
        }
        Some(trimmed)
    })
    .collect()
}

struct InvisibleFinding {
    line: usize,
    column: usize,
    codepoint: u32,
}

fn find_invisible_chars(text: &str) -> Vec<InvisibleFinding> {
    let mut findings = Vec::new();
    let mut line = 1usize;
    let mut col = 1usize;
    for (byte_idx, c) in text.char_indices() {
        if c == '\n' {
            line += 1;
            col = 1;
            continue;
        }
        let is_suspicious = matches!(
            c,
            '\u{00AD}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{2069}'
        ) || (c == '\u{FEFF}' && byte_idx > 0);
        if is_suspicious {
            findings.push(InvisibleFinding {
                line,
                column: col,
                codepoint: c as u32,
            });
        }
        col += 1;
    }
    findings
}

fn staged_git_files() -> Result<Vec<PathBuf>> {
    let output = Command::new("git")
        .args(["diff", "--cached", "--name-only", "--diff-filter=ACM"])
        .output()
        .context("failed to execute `git diff --cached`")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("`git diff --cached` failed: {}", stderr.trim());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .collect())
}

fn load_or_empty_json_object(path: &Path) -> Result<Value> {
    if !path.exists() {
        return Ok(json!({}));
    }
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read existing config `{}`", path.display()))?;
    if raw.trim().is_empty() {
        return Ok(json!({}));
    }
    let val: Value = serde_json::from_str(&raw)
        .with_context(|| format!("existing config `{}` is not valid JSON", path.display()))?;
    if !val.is_object() {
        anyhow::bail!("existing config `{}` must be a JSON object", path.display());
    }
    Ok(val)
}

fn build_claude_code_hooks_json(path: &Path) -> Result<String> {
    let mut root = load_or_empty_json_object(path)?;
    let root_obj = root
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("Claude settings root must be a JSON object"))?;

    let hooks_entry = root_obj
        .entry("hooks".to_owned())
        .or_insert_with(|| json!({}));
    if !hooks_entry.is_object() {
        *hooks_entry = json!({});
    }
    let Some(hooks_obj) = hooks_entry.as_object_mut() else {
        anyhow::bail!("`hooks` field must be a JSON object");
    };

    ensure_claude_hook_entry(
        hooks_obj,
        "PreToolUse",
        "Read|Bash",
        "ferkit hook check-tool-use",
    );
    ensure_claude_hook_entry(
        hooks_obj,
        "UserPromptSubmit",
        "",
        "ferkit hook check-prompt",
    );

    Ok(format!("{}\n", serde_json::to_string_pretty(&root)?))
}

fn ensure_claude_hook_entry(
    hooks_obj: &mut serde_json::Map<String, Value>,
    event_name: &str,
    matcher: &str,
    command: &str,
) {
    let event_arr = hooks_obj
        .entry(event_name.to_owned())
        .or_insert_with(|| json!([]));
    if !event_arr.is_array() {
        *event_arr = json!([]);
    }
    let Some(list) = event_arr.as_array_mut() else {
        return;
    };

    let already_present = list.iter().any(|entry| {
        entry
            .get("hooks")
            .and_then(Value::as_array)
            .is_some_and(|arr| {
                arr.iter()
                    .any(|h| h.get("command").and_then(Value::as_str) == Some(command))
            })
    });

    if !already_present {
        let mut entry = serde_json::Map::new();
        if !matcher.is_empty() {
            entry.insert("matcher".to_owned(), json!(matcher));
        }
        entry.insert(
            "hooks".to_owned(),
            json!([{
                "type": "command",
                "command": command,
            }]),
        );
        list.push(Value::Object(entry));
    }
}

fn build_cursor_hooks_json(path: &Path) -> Result<String> {
    let mut root = load_or_empty_json_object(path)?;
    let root_obj = root
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("Cursor hooks root must be a JSON object"))?;

    root_obj
        .entry("version".to_owned())
        .or_insert_with(|| json!(1));
    let hooks_entry = root_obj
        .entry("hooks".to_owned())
        .or_insert_with(|| json!({}));
    if !hooks_entry.is_object() {
        *hooks_entry = json!({});
    }
    let Some(hooks_obj) = hooks_entry.as_object_mut() else {
        anyhow::bail!("`hooks` field must be a JSON object");
    };

    for (event, command) in [
        ("beforeReadFile", "ferkit hook check-tool-use"),
        ("beforeShellExecution", "ferkit hook check-tool-use"),
        ("beforeSubmitPrompt", "ferkit hook check-prompt"),
    ] {
        let arr_val = hooks_obj
            .entry(event.to_owned())
            .or_insert_with(|| json!([]));
        if !arr_val.is_array() {
            *arr_val = json!([]);
        }
        if let Some(list) = arr_val.as_array_mut() {
            let exists = list
                .iter()
                .any(|item| item.get("command").and_then(Value::as_str) == Some(command));
            if !exists {
                list.push(json!({ "command": command }));
            }
        }
    }

    Ok(format!("{}\n", serde_json::to_string_pretty(&root)?))
}

fn build_git_pre_commit_script(path: &Path) -> Result<String> {
    const MARKER: &str = "ferkit hook pre-commit";
    if path.exists() {
        let existing = fs::read_to_string(path)
            .with_context(|| format!("failed to read existing hook `{}`", path.display()))?;
        if existing.contains(MARKER) {
            return Ok(existing);
        }
        let mut merged = existing;
        if !merged.ends_with('\n') {
            merged.push('\n');
        }
        merged.push_str("\n# FerKit secret & invisible-character pre-commit gate\n");
        merged.push_str("ferkit hook pre-commit\n");
        return Ok(merged);
    }

    Ok("#!/usr/bin/env sh\nset -eu\n\n# FerKit secret & invisible-character pre-commit gate\nferkit hook pre-commit\n".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn sensitive_filename_rules_match_expected_and_allow_templates() {
        assert!(is_sensitive_filename(Path::new(".env")));
        assert!(is_sensitive_filename(Path::new("app/.env.local")));
        assert!(is_sensitive_filename(Path::new(".env.production")));
        assert!(is_sensitive_filename(Path::new("capture.har")));
        assert!(is_sensitive_filename(Path::new("server.pem")));
        assert!(is_sensitive_filename(Path::new("tls.key")));
        assert!(is_sensitive_filename(Path::new("cert.p12")));
        assert!(is_sensitive_filename(Path::new("cert.pfx")));
        assert!(is_sensitive_filename(Path::new("/Users/dev/.ssh/id_rsa")));
        assert!(is_sensitive_filename(Path::new("id_ed25519")));
        assert!(is_sensitive_filename(Path::new("gcp_credentials.json")));
        assert!(is_sensitive_filename(Path::new("app-secrets.yaml")));
        assert!(is_sensitive_filename(Path::new("secret_config.toml")));

        assert!(!is_sensitive_filename(Path::new(".env.example")));
        assert!(!is_sensitive_filename(Path::new(".env.sample")));
        assert!(!is_sensitive_filename(Path::new(".env.template")));
        assert!(!is_sensitive_filename(Path::new(".env.dist")));
        assert!(!is_sensitive_filename(Path::new("id_rsa.pub")));
        assert!(!is_sensitive_filename(Path::new("src/main.rs")));
    }

    #[test]
    fn evaluate_tool_use_blocks_sensitive_file_and_bash_command() {
        let read_payload = json!({
            "tool_name": "Read",
            "tool_input": { "file_path": "/repo/.env.production" }
        })
        .to_string();
        let verdict = evaluate_tool_use_hook(&read_payload).unwrap();
        match verdict {
            HookVerdict::Block { payload, .. } => {
                assert_eq!(
                    payload["hookSpecificOutput"]["permissionDecision"],
                    json!("deny")
                );
                assert_eq!(payload["decision"], json!("block"));
            }
            HookVerdict::Allow => panic!("expected sensitive .env read to be blocked"),
        }

        let bash_payload = json!({
            "tool_name": "Bash",
            "tool_input": { "command": "cat ./secrets/capture.har | head" }
        })
        .to_string();
        assert!(matches!(
            evaluate_tool_use_hook(&bash_payload).unwrap(),
            HookVerdict::Block { .. }
        ));

        let safe_payload = json!({
            "tool_name": "Read",
            "tool_input": { "file_path": ".env.example" }
        })
        .to_string();
        assert_eq!(
            evaluate_tool_use_hook(&safe_payload).unwrap(),
            HookVerdict::Allow
        );
    }

    #[test]
    fn evaluate_prompt_blocks_secret_without_echoing_raw_value() {
        let secret = concat!("AKIA", "IOSFODNN7EXAMPLE");
        let payload = json!({
            "prompt": format!("Please debug why key {secret} fails")
        })
        .to_string();

        let verdict = evaluate_prompt_hook(&payload).unwrap();
        match verdict {
            HookVerdict::Block { reason, payload } => {
                assert!(
                    !reason.contains(secret),
                    "reason must never echo raw secret"
                );
                assert_eq!(payload["decision"], json!("block"));
            }
            HookVerdict::Allow => panic!("expected secret in prompt to be blocked"),
        }

        let clean = json!({ "prompt": "Refactor the JSON parser" }).to_string();
        assert_eq!(evaluate_prompt_hook(&clean).unwrap(), HookVerdict::Allow);
    }

    #[test]
    fn pre_commit_detects_secrets_and_bidi_chars_and_passes_clean_files() {
        let tmp = TempDir::new().unwrap();
        let clean_file = tmp.path().join("clean.rs");
        fs::write(&clean_file, "fn main() {}\n").unwrap();
        assert_eq!(run_pre_commit(&[clean_file], true).unwrap(), 0);

        let bidi_file = tmp.path().join("trojan.rs");
        fs::write(&bidi_file, "let x = \"safe\u{202E}evil\";\n").unwrap();
        assert_eq!(run_pre_commit(&[bidi_file], true).unwrap(), GATE_EXIT_CODE);

        let secret_file = tmp.path().join("leak.txt");
        let secret = concat!("ghp_", "1234567890abcdefghijklmnopqrstuvwxyz");
        fs::write(&secret_file, format!("token={secret}\n")).unwrap();
        assert_eq!(
            run_pre_commit(&[secret_file], true).unwrap(),
            GATE_EXIT_CODE
        );
    }

    #[test]
    fn install_hook_merges_idempotently_and_respects_dry_run() {
        let tmp = TempDir::new().unwrap();

        // Dry-run must not create any files.
        run_install_hook("claude-code", tmp.path(), true, true).unwrap();
        assert!(!tmp.path().join(".claude/settings.local.json").exists());

        // Existing user hook must be preserved across idempotent installs.
        let settings_path = tmp.path().join(".claude/settings.local.json");
        fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
        fs::write(
            &settings_path,
            r#"{"hooks":{"PreToolUse":[{"matcher":"Write","hooks":[{"type":"command","command":"my-custom-hook"}]}]}}"#,
        )
        .unwrap();

        run_install_hook("claude-code", tmp.path(), false, true).unwrap();
        run_install_hook("claude-code", tmp.path(), false, true).unwrap();

        let parsed: Value =
            serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
        let pre_tool = parsed["hooks"]["PreToolUse"].as_array().unwrap();
        assert_eq!(pre_tool.len(), 2);
        assert_eq!(pre_tool[0]["hooks"][0]["command"], json!("my-custom-hook"));
        assert_eq!(
            pre_tool[1]["hooks"][0]["command"],
            json!("ferkit hook check-tool-use")
        );

        // Git pre-commit hook creation and idempotency.
        run_install_hook("git-pre-commit", tmp.path(), false, true).unwrap();
        let hook_path = tmp.path().join(".git/hooks/pre-commit");
        assert!(hook_path.is_file());
        let content_first = fs::read_to_string(&hook_path).unwrap();
        run_install_hook("git-pre-commit", tmp.path(), false, true).unwrap();
        let content_second = fs::read_to_string(&hook_path).unwrap();
        assert_eq!(content_first, content_second);
    }
}
