//! Glob & `.gitignore` pattern matcher (`glob-test`) powered by `globset`.

use globset::{GlobBuilder, GlobMatcher};
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Matches newline-separated file paths against glob patterns (`**/*.rs`, `src/{a,b}/*.ts`,
/// `!target/**` negation rules, nested `{a,{b,c}}`, POSIX classes) powered by `globset`.
pub struct GlobTestTool;

impl Tool for GlobTestTool {
    fn id(&self) -> &'static str {
        "glob-test"
    }

    fn name(&self) -> &'static str {
        "Glob & .gitignore Matcher"
    }

    fn summary(&self) -> &'static str {
        "Test glob / .gitignore patterns (`**/*.rs`, `{a,b}`, `!exclude`) against file path lists"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["glob", "picomatch", "gitignore-test"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "glob",
            "gitignore",
            "wildcard",
            "path",
            "match",
            "picomatch",
            "pattern",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::text_opt(
                "pattern",
                "Glob Pattern(s)",
                "Glob pattern(s) separated by `;` (prefix `!` to negate, e.g. `**/*.rs;!target/**`)",
                "**/*.{rs,toml};!target/**",
            )
            .as_wide(),
            OptionSpec::bool_opt(
                "case_insensitive",
                "Case Insensitive",
                "Perform ASCII case-insensitive glob matching",
                false,
            ),
            OptionSpec::bool_opt(
                "only_matched",
                "Only Matched",
                "Output only the paths that matched the pattern rules",
                false,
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
        Some(ToolSample::single("Cargo.toml\ncrates/ferkit-core/src/lib.rs\ncrates/ferkit-gpui/src/main.rs\ntarget/debug/ferkit\nREADME.md\nscripts/release.sh"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        if raw.trim().is_empty() {
            return Err(ToolError::InvalidInput("input is empty".to_owned()));
        }

        let pat_str = options
            .get_str("pattern", "**/*.{rs,toml};!target/**")
            .trim();
        let case_insensitive = options.get_bool("case_insensitive", false);
        let only_matched = options.get_bool("only_matched", false);

        let rules = compile_glob_rules(pat_str, case_insensitive)?;
        if rules.is_empty() {
            return Err(ToolError::InvalidOption {
                key: "pattern".to_owned(),
                reason: "provide at least one glob pattern".to_owned(),
            });
        }

        let mut matched_paths = Vec::new();
        let mut unmatched_paths = Vec::new();
        let mut lines = Vec::new();

        for line in raw.lines() {
            cancel.check()?;
            let path = line.trim().replace('\\', "/");
            if path.is_empty() {
                continue;
            }
            let normalized = path.trim_start_matches("./");
            let is_match = evaluate_rules(&rules, normalized);
            if is_match {
                matched_paths.push(normalized.to_owned());
                lines.push(if only_matched {
                    normalized.to_owned()
                } else {
                    format!("[MATCH] {normalized}")
                });
            } else {
                unmatched_paths.push(normalized.to_owned());
                if !only_matched {
                    lines.push(format!("[SKIP ] {normalized}"));
                }
            }
        }

        let compiled_regexes: Vec<_> = rules
            .iter()
            .map(|r| json!({"pattern": r.raw, "negated": r.negated, "regex": r.regex_src}))
            .collect();

        let text = if only_matched {
            lines.join("\n")
        } else {
            let mut header = vec![
                format!(
                    "Matched {} / {} paths (rules: {})",
                    matched_paths.len(),
                    matched_paths.len() + unmatched_paths.len(),
                    pat_str
                ),
                "-".repeat(64),
            ];
            header.extend(lines);
            header.join("\n")
        };

        let structured = json!({
            "matched_count": matched_paths.len(),
            "unmatched_count": unmatched_paths.len(),
            "matched": matched_paths,
            "unmatched": unmatched_paths,
            "rules": compiled_regexes,
        });
        Ok(ToolOutput::with_structured(text, structured))
    }
}

struct CompiledGlob {
    raw: String,
    negated: bool,
    regex_src: String,
    matcher: GlobMatcher,
}

fn compile_glob_rules(pat_list: &str, case_insensitive: bool) -> ToolResult<Vec<CompiledGlob>> {
    let mut rules = Vec::new();
    for raw_part in pat_list.split([';', '\n']) {
        let trimmed = raw_part.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let (negated, body) = match trimmed.strip_prefix('!') {
            Some(rest) => (true, rest.trim()),
            None => (false, trimmed),
        };
        if body.is_empty() {
            continue;
        }
        let glob = GlobBuilder::new(body)
            .literal_separator(true)
            .case_insensitive(case_insensitive)
            .build()
            .map_err(|e| ToolError::InvalidOption {
                key: "pattern".to_owned(),
                reason: format!("invalid glob pattern `{trimmed}`: {e}"),
            })?;
        let regex_src = glob.regex().to_owned();
        let matcher = glob.compile_matcher();
        rules.push(CompiledGlob {
            raw: trimmed.to_owned(),
            negated,
            regex_src,
            matcher,
        });
    }
    Ok(rules)
}

fn evaluate_rules(rules: &[CompiledGlob], path: &str) -> bool {
    let has_positive = rules.iter().any(|r| !r.negated);
    let mut matched = !has_positive;
    for rule in rules {
        if rule.matcher.is_match(path) {
            matched = !rule.negated;
        }
    }
    matched
}
