//! RFC 6902 JSON Patch & RFC 7396 JSON Merge Patch applier (`json-patch-apply`),
//! powered by the `json-patch` crate.

use serde_json::{json, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Applies an RFC 6902 JSON Patch array or an RFC 7396 JSON Merge Patch object
/// onto a target JSON document (two-pane: left = target JSON, right = patch).
pub struct JsonPatchApplyTool;

impl Tool for JsonPatchApplyTool {
    fn id(&self) -> &'static str {
        "json-patch-apply"
    }

    fn name(&self) -> &'static str {
        "JSON Patch & Merge Applier"
    }

    fn summary(&self) -> &'static str {
        "Apply RFC 6902 JSON Patch operations or RFC 7396 Merge Patch (right) onto a JSON document (left)"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }

    fn is_two_pane(&self) -> bool {
        true
    }

    fn two_pane_labels(&self) -> (&'static str, &'static str, &'static str) {
        (
            "Target JSON Document",
            "RFC 6902 / Merge Patch",
            "Patched JSON Result",
        )
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["jpatch", "patch-json", "merge-patch"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["json", "patch", "rfc6902", "rfc7396", "merge", "apply"]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Patch Mode",
                "Auto-detect patch kind (array = RFC 6902, object = RFC 7396) or enforce one standard",
                vec!["auto", "rfc6902", "merge-patch"],
                "auto",
            ),
            OptionSpec::int_opt(
                "indent",
                "Indent Spaces",
                "Number of spaces per indentation level",
                2,
                Some(0),
                Some(8),
            ),
        ]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (Some("json"), Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::pair("{\n  \"service\": \"ferkit\",\n  \"version\": \"1.0.0\",\n  \"features\": [\"cli\", \"gpui\"]\n}", "[\n  { \"op\": \"replace\", \"path\": \"/version\", \"value\": \"2.0.0\" },\n  { \"op\": \"add\", \"path\": \"/features/-\", \"value\": \"mcp\" },\n  { \"op\": \"add\", \"path\": \"/offline\", \"value\": true }\n]"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let (left, right) = input.try_borrow_pair()?.ok_or_else(|| {
            ToolError::InvalidInput(
                "provide target JSON (left) and patch JSON (right), or separate with `\\n===\\n`"
                    .into(),
            )
        })?;
        if left.trim().is_empty() {
            return Err(ToolError::InvalidInput("input is empty".to_owned()));
        }
        let doc: Value = serde_json::from_str(&left)
            .map_err(|e| ToolError::InvalidInput(format!("target JSON parse error: {e}")))?;
        let patch: Value = serde_json::from_str(&right)
            .map_err(|e| ToolError::InvalidInput(format!("patch JSON parse error: {e}")))?;

        let mode = options.get_str("mode", "auto");
        let indent = options.get_i64("indent", 2).clamp(0, 8) as usize;

        let effective = match mode {
            "auto" => {
                if patch.is_array() {
                    "rfc6902"
                } else {
                    "merge-patch"
                }
            }
            "rfc6902" | "merge-patch" => mode,
            other => {
                return Err(ToolError::InvalidOption {
                    key: "mode".to_owned(),
                    reason: format!("unsupported mode `{other}`"),
                })
            }
        };

        let (result_doc, ops_applied) = match effective {
            "rfc6902" => {
                if !patch.is_array() {
                    return Err(ToolError::InvalidInput(
                        "RFC 6902 patch must be a JSON array of operations".into(),
                    ));
                }
                let ops: json_patch::Patch = serde_json::from_value(patch)
                    .map_err(|e| ToolError::InvalidInput(format!("invalid RFC 6902 patch: {e}")))?;
                cancel.check()?;
                // `json_patch::patch` restores failed operations via an undo stack; applying on a
                // clone and committing only on success additionally guarantees the target document
                // is never left partially modified.
                let mut next = doc.clone();
                json_patch::patch(&mut next, &ops).map_err(|e| {
                    ToolError::InvalidInput(format!("patch op #{}: {}", e.operation, e.kind))
                })?;
                cancel.check()?;
                (next, ops.len())
            }
            "merge-patch" => {
                cancel.check()?;
                let mut next = doc;
                json_patch::merge(&mut next, &patch);
                cancel.check()?;
                (next, 1)
            }
            _ => (doc, 0),
        };

        let text = serialize_with_indent(&result_doc, indent)?;
        let structured = json!({
            "mode": effective,
            "ops_applied": ops_applied,
            "result": result_doc,
        });
        Ok(ToolOutput::with_structured(text, structured))
    }
}

fn serialize_with_indent(doc: &Value, indent: usize) -> ToolResult<String> {
    if indent == 0 {
        serde_json::to_string(doc).map_err(|e| ToolError::Execution(e.to_string()))
    } else if indent == 2 {
        serde_json::to_string_pretty(doc).map_err(|e| ToolError::Execution(e.to_string()))
    } else {
        let spaces = vec![b' '; indent];
        let mut buf = Vec::new();
        let fmt = serde_json::ser::PrettyFormatter::with_indent(&spaces);
        let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
        serde::Serialize::serialize(doc, &mut ser)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        String::from_utf8(buf).map_err(|e| ToolError::Execution(e.to_string()))
    }
}
