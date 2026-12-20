//! SemVer 2.0.0 Parser, Bumper, Sorter & npm/Cargo Range Matcher (`semver-tool`) powered by `semver`.

use semver::{Version, VersionReq};
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Parses SemVer 2.0.0 versions, computes major/minor/patch/prerelease bumps, sorts version
/// lists by SemVer precedence, and tests versions against Cargo/npm ranges (`^`, `~`, `>=`, `||`).
pub struct SemverTool;

impl Tool for SemverTool {
    fn id(&self) -> &'static str {
        "semver-tool"
    }

    fn name(&self) -> &'static str {
        "SemVer Comparator & Range Checker"
    }

    fn summary(&self) -> &'static str {
        "Parse SemVer 2.0.0 versions, compute bumps, sort version lists, and test npm/Cargo ranges (^, ~, >=)"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["semver", "version-sort"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "semver", "version", "cargo", "npm", "range", "caret", "tilde", "bump", "sort",
            "compare",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Inspect/bump a version, sort a multi-line version list, or match versions against a range",
                vec!["inspect-and-bump", "sort-asc", "sort-desc", "match-range"],
                "inspect-and-bump",
            ),
            OptionSpec::text_opt(
                "range",
                "Version Range",
                "SemVer range expression for `match-range` (e.g. `^1.2.3`, `~1.4.0`, `>=1.0.0 <2.0.0 || ^3.0.0`)",
                "^1.2.0",
            ),
        ]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("1.12.3-beta.2"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ToolError::InvalidInput("input is empty".to_owned()));
        }

        let mode = options.get_str("mode", "inspect-and-bump");
        let lines: Vec<&str> = trimmed
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();

        match mode {
            "inspect-and-bump" => {
                let v = parse_version(lines[0])?;
                let pre: Vec<String> = if v.pre.is_empty() {
                    Vec::new()
                } else {
                    v.pre.as_str().split('.').map(str::to_owned).collect()
                };
                let build = (!v.build.is_empty()).then(|| v.build.as_str().to_owned());
                let payload = json!({
                    "valid": true,
                    "normalized": v.to_string(),
                    "major": v.major,
                    "minor": v.minor,
                    "patch": v.patch,
                    "prerelease": pre,
                    "build": build,
                    "is_prerelease": !v.pre.is_empty(),
                    "bumps": {
                        "next_patch": format!("{}.{}.{}", v.major, v.minor, v.patch.saturating_add(1)),
                        "next_minor": format!("{}.{}.0", v.major, v.minor.saturating_add(1)),
                        "next_major": format!("{}.0.0", v.major.saturating_add(1)),
                        "next_prerelease": format!("{}.{}.{}-rc.1", v.major, v.minor, v.patch.saturating_add(1)),
                    }
                });
                let text = serde_json::to_string_pretty(&payload)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, payload))
            }
            "sort-asc" | "sort-desc" => {
                let mut versions: Vec<Version> = Vec::with_capacity(lines.len());
                for l in &lines {
                    cancel.check()?;
                    versions.push(parse_version(l)?);
                }
                versions.sort();
                if mode == "sort-desc" {
                    versions.reverse();
                }
                let out_list: Vec<String> = versions.iter().map(Version::to_string).collect();
                let structured = json!({
                    "order": mode,
                    "count": out_list.len(),
                    "versions": out_list,
                });
                Ok(ToolOutput::with_structured(out_list.join("\n"), structured))
            }
            "match-range" => {
                let range_str = options.get_str("range", "^1.2.0").trim();
                let range = parse_semver_range(range_str)?;
                let mut results = Vec::new();
                let mut out_lines = vec![format!("Testing against SemVer range `{range_str}`:")];
                let mut matched_versions = Vec::new();

                for l in &lines {
                    cancel.check()?;
                    let v = parse_version(l)?;
                    let ok = range.iter().any(|req| req.matches(&v));
                    if ok {
                        matched_versions.push(v.clone());
                    }
                    out_lines.push(format!("  [{}] {}", if ok { "PASS" } else { "FAIL" }, v));
                    results.push(json!({"version": v.to_string(), "matches": ok}));
                }
                matched_versions.sort();
                let highest = matched_versions.last().map(Version::to_string);
                if let Some(ref h) = highest {
                    out_lines.push(format!("\nHighest matching version: {h}"));
                }
                let structured = json!({
                    "range": range_str,
                    "highest_match": highest,
                    "results": results,
                });
                Ok(ToolOutput::with_structured(
                    out_lines.join("\n"),
                    structured,
                ))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn parse_version(raw: &str) -> ToolResult<Version> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    Version::parse(stripped)
        .map_err(|e| ToolError::InvalidInput(format!("invalid SemVer 2.0.0 `{raw}`: {e}")))
}

/// Parses npm/Cargo SemVer ranges supporting `||` OR branches and whitespace or comma-separated
/// AND comparators (`^`, `~`, `>=`, `<=`, `>`, `<`, `=`, `*`/`x`).
fn parse_semver_range(expr: &str) -> ToolResult<Vec<VersionReq>> {
    let mut reqs = Vec::new();
    for branch in expr.split("||") {
        let trimmed = branch.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Normalize npm space-separated comparators (e.g. `>=1.0.0 <2.0.0`) into Cargo's comma syntax,
        // while also accepting `>= 1.0.0` spaces between operator and version and leading `v`.
        let tokens = tokenize_comparators(trimmed);
        if tokens.is_empty() {
            continue;
        }
        let normalized = tokens.join(", ");
        let req = VersionReq::parse(&normalized).map_err(|e| ToolError::InvalidOption {
            key: "range".to_owned(),
            reason: format!("invalid SemVer range `{expr}` (branch `{trimmed}`): {e}"),
        })?;
        reqs.push(req);
    }
    if reqs.is_empty() {
        return Err(ToolError::InvalidOption {
            key: "range".to_owned(),
            reason: "empty SemVer range".to_owned(),
        });
    }
    Ok(reqs)
}

fn tokenize_comparators(branch: &str) -> Vec<String> {
    let mut out = Vec::new();
    for comma_part in branch.split(',') {
        let mut raw_tokens = comma_part.split_whitespace().peekable();
        while let Some(tok) = raw_tokens.next() {
            let mut combined = if matches!(tok, ">=" | "<=" | ">" | "<" | "=" | "^" | "~") {
                if let Some(next) = raw_tokens.next() {
                    format!("{tok}{next}")
                } else {
                    tok.to_owned()
                }
            } else {
                tok.to_owned()
            };

            // Strip optional leading `v`/`V` after comparator operator (e.g., `^v1.2.0` -> `^1.2.0`).
            for op in [">=", "<=", ">", "<", "=", "^", "~"] {
                if let Some(rest) = combined.strip_prefix(op) {
                    if let Some(stripped) = rest.strip_prefix(['v', 'V']) {
                        combined = format!("{op}{stripped}");
                    }
                    break;
                }
            }
            if let Some(stripped) = combined.strip_prefix(['v', 'V']) {
                if stripped.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                    combined = stripped.to_owned();
                }
            }
            if combined.eq_ignore_ascii_case("x") {
                combined = "*".to_owned();
            } else if combined.contains(".x") || combined.contains(".X") {
                combined = combined.replace(".x", ".*").replace(".X", ".*");
            }
            out.push(combined);
        }
    }
    out
}
