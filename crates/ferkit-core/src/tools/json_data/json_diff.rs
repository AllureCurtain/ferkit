//! Semantic JSON Diff & RFC 6902 JSON Patch generator (`json-diff`).

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};
use crate::tools::util::extract_pair;

/// Performs a structural, key-order-independent JSON diff and outputs either a human-readable
/// report or RFC 6902 JSON Patch operations.
pub struct JsonDiffTool;

impl Tool for JsonDiffTool {
    fn id(&self) -> &'static str {
        "json-diff"
    }

    fn name(&self) -> &'static str {
        "Semantic JSON Diff"
    }

    fn summary(&self) -> &'static str {
        "Compare two JSON documents semantically (ignoring key order) and emit a diff report or RFC 6902 JSON Patch"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["jdiff", "json-compare", "json-patch"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["json", "diff", "compare", "patch", "rfc6902", "semantic"]
    }

    fn is_two_pane(&self) -> bool {
        true
    }

    fn two_pane_labels(&self) -> (&'static str, &'static str, &'static str) {
        ("Left JSON", "Right JSON", "Semantic Diff / RFC 6902 Patch")
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "format",
                "Output Format",
                "Emit a readable diff report, RFC 6902 JSON Patch array, or detailed JSON summary",
                vec!["report", "json-patch", "json"],
                "report",
            ),
            OptionSpec::bool_opt(
                "ignore_array_order",
                "Ignore Array Order",
                "Compare arrays as multisets by canonical JSON string before diffing",
                false,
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
        Some(ToolSample::pair("{\n  \"service\": \"ferkit\",\n  \"version\": \"0.1.0\",\n  \"tools\": 50,\n  \"features\": [\"cli\", \"gpui\"]\n}", "{\n  \"service\": \"ferkit\",\n  \"version\": \"0.2.0\",\n  \"tools\": 78,\n  \"features\": [\"cli\", \"gpui\", \"mcp\"],\n  \"offline\": true\n}"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let (left_text, right_text) = extract_pair(input)?;
        let left: Value = serde_json::from_str(&left_text)
            .map_err(|e| ToolError::InvalidInput(format!("left JSON parse error: {e}")))?;
        let right: Value = serde_json::from_str(&right_text)
            .map_err(|e| ToolError::InvalidInput(format!("right JSON parse error: {e}")))?;

        let format = options.get_str("format", "report");
        let ignore_array_order = options.get_bool("ignore_array_order", false);

        let left_norm = if ignore_array_order {
            normalize_arrays(&left)
        } else {
            left
        };
        let right_norm = if ignore_array_order {
            normalize_arrays(&right)
        } else {
            right
        };

        let mut ops = Vec::new();
        diff_values("", &left_norm, &right_norm, &mut ops, cancel)?;

        let added = ops.iter().filter(|o| o.op == "add").count();
        let removed = ops.iter().filter(|o| o.op == "remove").count();
        let replaced = ops.iter().filter(|o| o.op == "replace").count();
        let equal = ops.is_empty();

        let patch_json: Vec<Value> = ops.iter().map(DiffOp::to_rfc6902).collect();
        let structured = json!({
            "equal": equal,
            "added": added,
            "removed": removed,
            "replaced": replaced,
            "total_changes": ops.len(),
            "patch": patch_json,
        });

        let rendered = match format {
            "json-patch" => serde_json::to_string_pretty(&patch_json)
                .map_err(|e| ToolError::Execution(e.to_string()))?,
            "json" => serde_json::to_string_pretty(&structured)
                .map_err(|e| ToolError::Execution(e.to_string()))?,
            "report" => format_report(&ops, added, removed, replaced),
            other => {
                return Err(ToolError::InvalidOption {
                    key: "format".to_owned(),
                    reason: format!("unsupported format `{other}`"),
                });
            }
        };

        Ok(ToolOutput::with_structured(rendered, structured))
    }
}

struct DiffOp {
    op: &'static str,
    path: String,
    old_value: Option<Value>,
    new_value: Option<Value>,
}

impl DiffOp {
    fn to_rfc6902(&self) -> Value {
        let pointer = if self.path.is_empty() {
            String::new()
        } else {
            self.path.clone()
        };
        match self.op {
            "add" => json!({ "op": "add", "path": pointer, "value": self.new_value }),
            "remove" => json!({ "op": "remove", "path": pointer }),
            _ => json!({ "op": "replace", "path": pointer, "value": self.new_value }),
        }
    }
}

fn escape_pointer_segment(seg: &str) -> String {
    seg.replace('~', "~0").replace('/', "~1")
}

fn diff_values(
    path: &str,
    left: &Value,
    right: &Value,
    ops: &mut Vec<DiffOp>,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    cancel.check()?;
    if left == right {
        return Ok(());
    }

    match (left, right) {
        (Value::Object(lmap), Value::Object(rmap)) => {
            let mut keys: BTreeSet<&String> = BTreeSet::new();
            keys.extend(lmap.keys());
            keys.extend(rmap.keys());
            for key in keys {
                let child_path = format!("{path}/{}", escape_pointer_segment(key));
                match (lmap.get(key), rmap.get(key)) {
                    (Some(lv), Some(rv)) => diff_values(&child_path, lv, rv, ops, cancel)?,
                    (Some(lv), None) => ops.push(DiffOp {
                        op: "remove",
                        path: child_path,
                        old_value: Some(lv.clone()),
                        new_value: None,
                    }),
                    (None, Some(rv)) => ops.push(DiffOp {
                        op: "add",
                        path: child_path,
                        old_value: None,
                        new_value: Some(rv.clone()),
                    }),
                    (None, None) => {}
                }
            }
        }
        (Value::Array(larr), Value::Array(rarr)) => {
            let common = larr.len().min(rarr.len());
            for i in 0..common {
                let child_path = format!("{path}/{i}");
                diff_values(&child_path, &larr[i], &rarr[i], ops, cancel)?;
            }
            if rarr.len() > larr.len() {
                for (i, item) in rarr.iter().enumerate().skip(common) {
                    ops.push(DiffOp {
                        op: "add",
                        path: format!("{path}/{i}"),
                        old_value: None,
                        new_value: Some(item.clone()),
                    });
                }
            } else if larr.len() > rarr.len() {
                // Emit removals from the end so RFC 6902 patch indices stay valid when applied sequentially.
                for i in (common..larr.len()).rev() {
                    ops.push(DiffOp {
                        op: "remove",
                        path: format!("{path}/{i}"),
                        old_value: Some(larr[i].clone()),
                        new_value: None,
                    });
                }
            }
        }
        _ => {
            ops.push(DiffOp {
                op: "replace",
                path: path.to_owned(),
                old_value: Some(left.clone()),
                new_value: Some(right.clone()),
            });
        }
    }
    Ok(())
}

fn normalize_arrays(val: &Value) -> Value {
    match val {
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                out.insert(k.clone(), normalize_arrays(v));
            }
            Value::Object(out)
        }
        Value::Array(arr) => {
            let mut items: Vec<(String, Value)> = arr
                .iter()
                .map(|v| {
                    let norm = normalize_arrays(v);
                    let key = canonical_sort_key(&norm);
                    (key, norm)
                })
                .collect();
            items.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Array(items.into_iter().map(|(_, v)| v).collect())
        }
        other => other.clone(),
    }
}

fn canonical_sort_key(v: &Value) -> String {
    match v {
        Value::Object(map) => {
            let mut pairs: Vec<(&String, &Value)> = map.iter().collect();
            pairs.sort_by(|a, b| a.0.cmp(b.0));
            let inner: Vec<String> = pairs
                .into_iter()
                .map(|(k, val)| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(k).unwrap_or_default(),
                        canonical_sort_key(val)
                    )
                })
                .collect();
            format!("{{{}}}", inner.join(","))
        }
        Value::Array(arr) => {
            let inner: Vec<String> = arr.iter().map(canonical_sort_key).collect();
            format!("[{}]", inner.join(","))
        }
        _ => serde_json::to_string(v).unwrap_or_default(),
    }
}

fn format_report(ops: &[DiffOp], added: usize, removed: usize, replaced: usize) -> String {
    if ops.is_empty() {
        return "JSON documents are semantically identical (0 differences).".to_owned();
    }
    let mut lines = vec![
        format!(
            "Semantic JSON Diff: {} change(s) (+{} added, -{} removed, ~{} modified)",
            ops.len(),
            added,
            removed,
            replaced
        ),
        String::new(),
    ];
    for op in ops {
        let p = if op.path.is_empty() { "/" } else { &op.path };
        match op.op {
            "add" => lines.push(format!(
                "+ {p}: {}",
                compact_val(op.new_value.as_ref().unwrap_or(&Value::Null))
            )),
            "remove" => lines.push(format!(
                "- {p}: {}",
                compact_val(op.old_value.as_ref().unwrap_or(&Value::Null))
            )),
            _ => lines.push(format!(
                "~ {p}: {} -> {}",
                compact_val(op.old_value.as_ref().unwrap_or(&Value::Null)),
                compact_val(op.new_value.as_ref().unwrap_or(&Value::Null))
            )),
        }
    }
    lines.join("\n")
}

fn compact_val(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "null".to_owned())
}
