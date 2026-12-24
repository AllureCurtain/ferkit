//! High-performance large-text Diff powered by `imara-diff` (Histogram) and `ropey::Rope`.

use std::borrow::Cow;

use imara_diff::{Algorithm, BasicLineDiffPrinter, Diff, InternedInput, UnifiedDiffConfig};
use ropey::LineType;
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Computes unified line diffs over 100K+ line buffers without blocking or quadratic blowup.
pub struct TextDiffTool;

impl Tool for TextDiffTool {
    fn id(&self) -> &'static str {
        "text-diff"
    }

    fn name(&self) -> &'static str {
        "Large-Text Diff (Histogram)"
    }

    fn summary(&self) -> &'static str {
        "Compare two large text buffers using Git's Histogram diff algorithm (imara-diff)"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }

    fn is_two_pane(&self) -> bool {
        true
    }

    fn supports_native_diff(&self) -> bool {
        true
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["diff"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["diff", "compare", "patch", "histogram", "myers", "merge"]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::int_opt(
                "context_lines",
                "Context Lines",
                "Number of unchanged surrounding lines per diff hunk",
                3,
                Some(0),
                Some(20),
            ),
            OptionSpec::bool_opt(
                "ignore_whitespace",
                "Ignore Trailing Whitespace",
                "Trim trailing horizontal whitespace on each line before diffing",
                false,
            ),
            OptionSpec::select_opt(
                "algorithm",
                "Diff Algorithm",
                "Histogram (fast & human-readable) or Myers",
                vec!["histogram", "myers"],
                "histogram",
            ),
        ]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("diff"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::pair("fn main() {\n    println!(\"hello world\");\n    let version = 1;\n}\n", "fn main() {\n    println!(\"hello ferkit\");\n    let version = 2;\n    println!(\"gpu ready\");\n}\n"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let (raw_left, raw_right) = input.try_borrow_pair()?.ok_or_else(|| {
            ToolError::InvalidInput(
                "diff requires two inputs (pass `--right` / `--right-file` in CLI, or separate single stdin with a `===` line)".to_owned(),
            )
        })?;

        let ignore_ws = options.get_bool("ignore_whitespace", false);
        let context_lines = options.get_i64("context_lines", 3).clamp(0, 20) as u32;
        let algorithm = match options.get_str("algorithm", "histogram") {
            "myers" => Algorithm::Myers,
            _ => Algorithm::Histogram,
        };

        let left: Cow<'_, str> = if ignore_ws {
            Cow::Owned(normalize_trailing_ws(&raw_left))
        } else {
            raw_left
        };
        let right: Cow<'_, str> = if ignore_ws {
            Cow::Owned(normalize_trailing_ws(&raw_right))
        } else {
            raw_right
        };

        let left_lines = match input {
            ToolInput::RopePair { left: r, .. } if !ignore_ws => r.len_lines(LineType::LF),
            _ => count_lines(&left),
        };
        let right_lines = match input {
            ToolInput::RopePair { right: r, .. } if !ignore_ws => r.len_lines(LineType::LF),
            _ => count_lines(&right),
        };

        cancel.check()?;
        let interned = InternedInput::new(left.as_ref(), right.as_ref());
        let mut diff = Diff::compute(algorithm, &interned);
        diff.postprocess_lines(&interned);

        cancel.check()?;
        let additions = diff.count_additions();
        let removals = diff.count_removals();
        let hunk_count = diff.hunks().count();

        let mut cfg = UnifiedDiffConfig::default();
        cfg.context_len(context_lines);
        let hunks_body = diff
            .unified_diff(&BasicLineDiffPrinter(&interned.interner), cfg, &interned)
            .to_string();
        let patch = if hunks_body.is_empty() {
            String::new()
        } else {
            format!("--- a/original\n+++ b/modified\n{hunks_body}")
        };

        const MAX_INLINE_PATCH_BYTES: usize = 512 * 1024;
        let structured = if patch.len() <= MAX_INLINE_PATCH_BYTES {
            json!({
                "identical": additions == 0 && removals == 0,
                "additions": additions,
                "removals": removals,
                "hunks": hunk_count,
                "left_lines": left_lines,
                "right_lines": right_lines,
                "patch_bytes": patch.len(),
                "patch": patch,
            })
        } else {
            json!({
                "identical": additions == 0 && removals == 0,
                "additions": additions,
                "removals": removals,
                "hunks": hunk_count,
                "left_lines": left_lines,
                "right_lines": right_lines,
                "patch_bytes": patch.len(),
                "patch_omitted_large": true,
            })
        };

        Ok(ToolOutput::with_structured(patch, structured))
    }
}

fn count_lines(text: &str) -> usize {
    if text.is_empty() {
        0
    } else {
        text.as_bytes().iter().filter(|&&b| b == b'\n').count() + 1
    }
}

fn normalize_trailing_ws(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (idx, line) in text.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        out.push_str(line.trim_end_matches([' ', '\t', '\r']));
    }
    out
}
