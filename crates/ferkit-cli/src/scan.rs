//! Offline repository secret & PII scanner (`ferkit scan`) with Text, JSON, and SARIF 2.1.0 output.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::ValueEnum;
use ferkit_core::{
    AirlockOptions, AirlockVault, CancellationToken, ToolInput, ToolOptions, ToolRegistry,
};
use globset::{Glob, GlobSet, GlobSetBuilder};
use serde::Serialize;
use serde_json::{json, Value};

/// Maximum file size scanned (2 MiB).
const MAX_SCAN_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// Exit code returned when one or more findings are detected.
const FINDINGS_EXIT_CODE: u8 = 3;

const SKIPPED_DIRS: &[&str] = &[".git", "target", "node_modules", "dist", ".gemini-task"];

/// Supported output formats for `ferkit scan`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ScanFormat {
    Text,
    Json,
    Sarif,
}

/// A single redacted finding produced by `ferkit scan` (never contains raw secret values).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ScanFinding {
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub rule_id: String,
    pub label: String,
    pub severity: String,
    pub masked_preview: String,
}

/// Recursively scans files under `paths` for leaked credentials (and optional PII), formatting
/// findings as plain text, JSON, or SARIF 2.1.0.
///
/// Returns `Ok(0)` when clean or `Ok(3)` when findings are present.
pub fn run_scan(
    paths: &[PathBuf],
    globs: &[String],
    format: ScanFormat,
    include_pii: bool,
    out_file: Option<&Path>,
) -> Result<u8> {
    let glob_set = build_glob_set(globs)?;
    let roots: Vec<PathBuf> = if paths.is_empty() {
        vec![PathBuf::from(".")]
    } else {
        paths.to_vec()
    };

    let mut files = Vec::new();
    for root in &roots {
        collect_files(root, glob_set.as_ref(), &mut files)?;
    }
    files.sort();
    files.dedup();

    let registry = ToolRegistry::with_builtin_tools();
    let secret_tool = registry
        .get("secret-scan")
        .ok_or_else(|| anyhow::anyhow!("built-in `secret-scan` tool is unavailable"))?;
    let secret_opts = ToolOptions::from_pairs(&secret_tool.options_schema(), [("mode", "json")])
        .map_err(|e| anyhow::anyhow!("failed to configure secret-scan options: {e}"))?;

    let mut findings: Vec<ScanFinding> = Vec::new();
    let mut scanned_files = 0usize;

    for path in &files {
        let Ok(meta) = fs::metadata(path) else {
            continue;
        };
        if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_SCAN_FILE_BYTES {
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
        let display_path = normalize_display_path(path);

        // 1. Secret rules via `secret-scan`.
        let input = ToolInput::from_text(text.as_str());
        if let Ok(out) = secret_tool.execute(&input, &secret_opts, &CancellationToken::new()) {
            if let Some(arr) = out
                .structured
                .as_ref()
                .and_then(|v| v.get("findings"))
                .and_then(Value::as_array)
            {
                for item in arr {
                    findings.push(ScanFinding {
                        file: display_path.clone(),
                        line: item.get("line").and_then(Value::as_u64).unwrap_or(1) as usize,
                        column: item.get("column").and_then(Value::as_u64).unwrap_or(1) as usize,
                        rule_id: item
                            .get("rule")
                            .and_then(Value::as_str)
                            .unwrap_or("secret")
                            .to_owned(),
                        label: item
                            .get("label")
                            .and_then(Value::as_str)
                            .unwrap_or("Secret")
                            .to_owned(),
                        severity: item
                            .get("severity")
                            .and_then(Value::as_str)
                            .unwrap_or("HIGH")
                            .to_owned(),
                        masked_preview: item
                            .get("masked_match")
                            .and_then(Value::as_str)
                            .unwrap_or("***")
                            .to_owned(),
                    });
                }
            }
        }

        // 2. Optional PII detection via `AirlockVault` (line-by-line for exact line/column).
        if include_pii {
            collect_pii_findings(&display_path, &text, &mut findings);
        }
    }

    let rendered = match format {
        ScanFormat::Text => render_text_report(scanned_files, &findings),
        ScanFormat::Json => render_json_report(scanned_files, &findings)?,
        ScanFormat::Sarif => render_sarif_report(&findings)?,
    };

    if let Some(dest) = out_file {
        if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).with_context(|| {
                format!("failed to create output directory `{}`", parent.display())
            })?;
        }
        fs::write(dest, rendered.as_bytes())
            .with_context(|| format!("failed to write scan report to `{}`", dest.display()))?;
    } else {
        let mut stdout = io::stdout().lock();
        stdout.write_all(rendered.as_bytes())?;
        if !rendered.ends_with('\n') {
            stdout.write_all(b"\n")?;
        }
        stdout.flush()?;
    }

    Ok(if findings.is_empty() {
        0
    } else {
        FINDINGS_EXIT_CODE
    })
}

fn build_glob_set(globs: &[String]) -> Result<Option<GlobSet>> {
    if globs.is_empty() {
        return Ok(None);
    }
    let mut builder = GlobSetBuilder::new();
    for pattern in globs {
        let glob =
            Glob::new(pattern).with_context(|| format!("invalid glob pattern `{pattern}`"))?;
        builder.add(glob);
    }
    let set = builder.build().context("failed to compile glob set")?;
    Ok(Some(set))
}

fn collect_files(path: &Path, glob_set: Option<&GlobSet>, out: &mut Vec<PathBuf>) -> Result<()> {
    if !path.exists() {
        anyhow::bail!("scan path does not exist: `{}`", path.display());
    }

    if path.is_file() {
        if matches_glob(path, glob_set) {
            out.push(path.to_path_buf());
        }
        return Ok(());
    }

    if !path.is_dir() {
        return Ok(());
    }

    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let child = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                if let Some(name) = child.file_name().and_then(|n| n.to_str()) {
                    if SKIPPED_DIRS.contains(&name) {
                        continue;
                    }
                }
                stack.push(child);
            } else if ft.is_file() && matches_glob(&child, glob_set) {
                out.push(child);
            }
        }
    }

    Ok(())
}

fn matches_glob(path: &Path, glob_set: Option<&GlobSet>) -> bool {
    let Some(set) = glob_set else {
        return true;
    };
    if set.is_match(path) {
        return true;
    }
    if let Some(name) = path.file_name() {
        if set.is_match(name) {
            return true;
        }
    }
    let normalized = normalize_display_path(path);
    set.is_match(normalized.as_str())
}

fn normalize_display_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    raw.strip_prefix("./").unwrap_or(&raw).to_owned()
}

fn collect_pii_findings(file: &str, text: &str, out: &mut Vec<ScanFinding>) {
    let opts = AirlockOptions {
        include_pii: true,
        include_dotenv_keys: false,
    };
    let cancel = CancellationToken::new();

    for (idx, raw_line) in text.lines().enumerate() {
        if raw_line.trim().is_empty() {
            continue;
        }
        let mut vault = AirlockVault::new();
        let Ok(report) = vault.seal_text(raw_line, &opts, &cancel) else {
            continue;
        };
        for meta in report.replacements {
            if !meta.rule_id.starts_with("pii-") {
                continue;
            }
            let col = report
                .sealed_text
                .find(&meta.token)
                .map(|byte_pos| report.sealed_text[..byte_pos].chars().count() + 1)
                .unwrap_or(1);
            out.push(ScanFinding {
                file: file.to_owned(),
                line: idx + 1,
                column: col,
                rule_id: meta.rule_id,
                label: meta.label,
                severity: meta.severity,
                masked_preview: meta.masked_preview,
            });
        }
    }
}

fn render_text_report(scanned_files: usize, findings: &[ScanFinding]) -> String {
    if findings.is_empty() {
        return format!("FerKit scan: clean ({scanned_files} file(s) scanned).\n");
    }
    let mut lines = Vec::with_capacity(findings.len() + 2);
    lines.push(format!(
        "FerKit scan: detected {} finding(s) across {scanned_files} file(s):",
        findings.len()
    ));
    for (idx, f) in findings.iter().enumerate() {
        lines.push(format!(
            "{:>3}. [{}] {}:{}:{}  {} ({})  {}",
            idx + 1,
            f.severity,
            f.file,
            f.line,
            f.column,
            f.label,
            f.rule_id,
            f.masked_preview
        ));
    }
    lines.push(String::new());
    lines.join("\n")
}

fn render_json_report(scanned_files: usize, findings: &[ScanFinding]) -> Result<String> {
    let payload = json!({
        "ok": findings.is_empty(),
        "scanned_files": scanned_files,
        "total_findings": findings.len(),
        "findings": findings,
    });
    Ok(format!("{}\n", serde_json::to_string_pretty(&payload)?))
}

fn sarif_level(severity: &str) -> &'static str {
    match severity.to_ascii_uppercase().as_str() {
        "CRITICAL" | "HIGH" => "error",
        "MEDIUM" => "warning",
        _ => "note",
    }
}

/// Renders findings as a valid SARIF 2.1.0 JSON document (never includes raw secrets).
pub fn render_sarif_report(findings: &[ScanFinding]) -> Result<String> {
    let mut rules_map: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    for f in findings {
        rules_map
            .entry(f.rule_id.as_str())
            .or_insert((f.label.as_str(), f.severity.as_str()));
    }

    let rules: Vec<Value> = rules_map
        .into_iter()
        .map(|(id, (label, severity))| {
            json!({
                "id": id,
                "shortDescription": { "text": label },
                "defaultConfiguration": { "level": sarif_level(severity) },
            })
        })
        .collect();

    let results: Vec<Value> = findings
        .iter()
        .map(|f| {
            json!({
                "ruleId": f.rule_id,
                "level": sarif_level(&f.severity),
                "message": {
                    "text": format!("{} detected (masked: {})", f.label, f.masked_preview),
                },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": f.file },
                        "region": {
                            "startLine": f.line,
                            "startColumn": f.column,
                        }
                    }
                }]
            })
        })
        .collect();

    let sarif = json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "FerKit",
                    "version": env!("CARGO_PKG_VERSION"),
                    "informationUri": "https://github.com/AllureCurtain/ferkit",
                    "rules": rules,
                }
            },
            "results": results,
        }]
    });

    Ok(format!("{}\n", serde_json::to_string_pretty(&sarif)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn scan_clean_directory_returns_zero_and_skips_ignored_dirs() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("ok.txt"), "hello world\n").unwrap();

        // Secrets inside `.git` or `node_modules` must be skipped.
        let secret = concat!("AKIA", "IOSFODNN7EXAMPLE");
        fs::create_dir_all(tmp.path().join("node_modules/pkg")).unwrap();
        fs::write(
            tmp.path().join("node_modules/pkg/leak.js"),
            format!("const k = '{secret}';\n"),
        )
        .unwrap();

        // Binary file with NUL byte must be skipped.
        fs::write(
            tmp.path().join("blob.bin"),
            format!("\0binary{secret}").as_bytes(),
        )
        .unwrap();

        let code = run_scan(
            &[tmp.path().to_path_buf()],
            &[],
            ScanFormat::Json,
            false,
            None,
        )
        .unwrap();
        assert_eq!(code, 0);
    }

    #[test]
    fn scan_detects_secret_and_emits_valid_sarif_without_raw_secret() {
        let tmp = TempDir::new().unwrap();
        let secret = concat!("ghp_", "1234567890abcdefghijklmnopqrstuvwxyz");
        let target = tmp.path().join("config.env");
        fs::write(&target, format!("GITHUB_TOKEN={secret}\n")).unwrap();

        let sarif_out = tmp.path().join("report.sarif");
        let code = run_scan(
            &[tmp.path().to_path_buf()],
            &["*.env".to_owned()],
            ScanFormat::Sarif,
            false,
            Some(&sarif_out),
        )
        .unwrap();
        assert_eq!(code, FINDINGS_EXIT_CODE);

        let raw = fs::read_to_string(&sarif_out).unwrap();
        assert!(
            !raw.contains(secret),
            "SARIF output must never contain raw secret"
        );

        let parsed: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["version"], json!("2.1.0"));
        let results = parsed["runs"][0]["results"].as_array().unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["ruleId"], json!("github-token"));
        assert_eq!(results[0]["level"], json!("error"));
        assert_eq!(
            results[0]["locations"][0]["physicalLocation"]["region"]["startLine"],
            json!(1)
        );
    }

    #[test]
    fn scan_with_include_pii_detects_email_and_masks_it() {
        let tmp = TempDir::new().unwrap();
        let email = "alice.wonderland@example.com";
        let f = tmp.path().join("users.log");
        fs::write(&f, format!("contact={email}\n")).unwrap();

        let json_out = tmp.path().join("pii.json");
        let code = run_scan(&[f], &[], ScanFormat::Json, true, Some(&json_out)).unwrap();
        assert_eq!(code, FINDINGS_EXIT_CODE);

        let raw = fs::read_to_string(&json_out).unwrap();
        assert!(
            !raw.contains(email),
            "JSON output must never contain raw email"
        );
        let parsed: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["total_findings"], json!(1));
        assert_eq!(parsed["findings"][0]["rule_id"], json!("pii-email"));
    }
}
