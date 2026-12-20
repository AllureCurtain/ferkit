//! JSON Flattener, Unflattener & Payload Size Analyzer (`json-flatten`).

use serde_json::{json, Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Flattens nested JSON into dotted paths, reconstructs nested JSON from flat maps,
/// or analyzes byte-size weights across JSON keys and branches.
pub struct JsonFlattenTool;

impl Tool for JsonFlattenTool {
    fn id(&self) -> &'static str {
        "json-flatten"
    }

    fn name(&self) -> &'static str {
        "JSON Flatten & Size Analyzer"
    }

    fn summary(&self) -> &'static str {
        "Flatten nested JSON to path keys, unflatten dotted maps back to objects, or analyze node byte sizes"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["jflat", "unflatten", "json-size"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "json",
            "flatten",
            "unflatten",
            "nest",
            "size",
            "weight",
            "analyzer",
            "i18n",
            "dot",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Flatten nested JSON, unflatten dotted keys, or rank nodes by byte size",
                vec!["flatten", "unflatten", "size-analyze"],
                "flatten",
            ),
            OptionSpec::text_opt(
                "delimiter",
                "Path Delimiter",
                "Separator placed between nested object keys (default `.`)",
                ".",
            ),
            OptionSpec::bool_opt(
                "flatten_arrays",
                "Flatten Arrays",
                "Expand array elements using numeric indices (e.g. `items.0.name`)",
                true,
            ),
        ]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (Some("json"), Some("json"))
    }

    fn invert_options(&self, options: &mut ToolOptions) -> bool {
        let next = match options.get_str("mode", "flatten") {
            "flatten" => Some("unflatten"),
            "unflatten" => Some("flatten"),
            _ => None,
        };
        if let Some(m) = next {
            options.insert("mode", crate::OptionValue::Text(m.to_owned()));
            true
        } else {
            false
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("{\"app\":{\"name\":\"FerKit\",\"ports\":[8080,8443]},\"db\":{\"host\":\"localhost\",\"tls\":true}}"))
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

        let value: Value = serde_json::from_str(&raw)
            .map_err(|e| ToolError::InvalidInput(format!("invalid JSON: {e}")))?;

        let mode = options.get_str("mode", "flatten");
        let delimiter = options.get_str("delimiter", ".");
        let delimiter = if delimiter.is_empty() { "." } else { delimiter };
        let flatten_arrays = options.get_bool("flatten_arrays", true);

        match mode {
            "flatten" => {
                let mut out = Map::new();
                flatten_value(&value, "", delimiter, flatten_arrays, &mut out, cancel)?;
                let obj = Value::Object(out);
                let text = serde_json::to_string_pretty(&obj)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, obj))
            }
            "unflatten" => {
                let map = value.as_object().ok_or_else(|| {
                    ToolError::InvalidInput(
                        "unflatten mode expects a flat JSON object (`{\"a.b\": 1}`)".into(),
                    )
                })?;
                let nested = unflatten_object(map, delimiter, cancel)?;
                let text = serde_json::to_string_pretty(&nested)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, nested))
            }
            "size-analyze" => {
                let total_bytes = serde_json::to_string(&value)
                    .map_err(|e| ToolError::Execution(e.to_string()))?
                    .len();
                let mut entries: Vec<(String, usize, &'static str)> = Vec::new();
                collect_sizes(&value, "$", 0, &mut entries, cancel)?;
                entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                let top: Vec<_> = entries.into_iter().take(50).collect();

                let mut lines = Vec::new();
                lines.push(format!("Total Compact JSON Size: {total_bytes} bytes"));
                lines.push(format!(
                    "{:<44} {:>10} {:>8}  Type",
                    "Path", "Bytes", "Share"
                ));
                lines.push("-".repeat(74));
                let mut rows = Vec::new();
                for (path, bytes, kind) in &top {
                    let pct = if total_bytes == 0 {
                        0.0
                    } else {
                        (*bytes as f64 / total_bytes as f64) * 100.0
                    };
                    lines.push(format!(
                        "{:<44} {:>10} {:>7.2}%  {}",
                        truncate_path(path, 44),
                        bytes,
                        pct,
                        kind
                    ));
                    rows.push(json!({
                        "path": path,
                        "bytes": bytes,
                        "percent": (pct * 100.0).round() / 100.0,
                        "type": kind,
                    }));
                }

                let structured = json!({
                    "total_bytes": total_bytes,
                    "nodes": rows,
                });
                Ok(ToolOutput::with_structured(lines.join("\n"), structured))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!(
                    "unsupported mode `{other}` (expected flatten, unflatten, or size-analyze)"
                ),
            }),
        }
    }
}

fn truncate_path(path: &str, max_chars: usize) -> String {
    let count = path.chars().count();
    if count <= max_chars {
        path.to_owned()
    } else {
        let mut s: String = path.chars().take(max_chars.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

fn flatten_value(
    val: &Value,
    prefix: &str,
    delim: &str,
    flatten_arrays: bool,
    out: &mut Map<String, Value>,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    cancel.check()?;
    match val {
        Value::Object(map) if !map.is_empty() => {
            for (k, v) in map {
                let next = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}{delim}{k}")
                };
                flatten_value(v, &next, delim, flatten_arrays, out, cancel)?;
            }
        }
        Value::Array(arr) if flatten_arrays && !arr.is_empty() => {
            for (idx, v) in arr.iter().enumerate() {
                let next = if prefix.is_empty() {
                    idx.to_string()
                } else {
                    format!("{prefix}{delim}{idx}")
                };
                flatten_value(v, &next, delim, flatten_arrays, out, cancel)?;
            }
        }
        _ => {
            let key = if prefix.is_empty() {
                "$".to_owned()
            } else {
                prefix.to_owned()
            };
            out.insert(key, val.clone());
        }
    }
    Ok(())
}

fn unflatten_object(
    flat: &Map<String, Value>,
    delim: &str,
    cancel: &CancellationToken,
) -> ToolResult<Value> {
    let mut root = Value::Object(Map::new());
    for (raw_key, val) in flat {
        cancel.check()?;
        let segments = split_flat_key(raw_key, delim);
        if segments.is_empty() {
            continue;
        }
        insert_path(&mut root, &segments, val.clone());
    }
    Ok(root)
}

fn split_flat_key(key: &str, delim: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in key.split(delim) {
        if part.contains('[') && part.ends_with(']') {
            let mut rest = part;
            while let Some(open) = rest.find('[') {
                let head = &rest[..open];
                if !head.is_empty() {
                    out.push(head.to_owned());
                }
                if let Some(close) = rest[open + 1..].find(']') {
                    let idx_part = &rest[open + 1..open + 1 + close];
                    if !idx_part.is_empty() {
                        out.push(idx_part.to_owned());
                    }
                    rest = &rest[open + 2 + close..];
                } else {
                    break;
                }
            }
            if !rest.is_empty() {
                out.push(rest.to_owned());
            }
        } else if !part.is_empty() {
            out.push(part.to_owned());
        }
    }
    out
}

fn insert_path(target: &mut Value, segments: &[String], val: Value) {
    if segments.is_empty() {
        *target = val;
        return;
    }
    let head = &segments[0];
    let tail = &segments[1..];
    let next_is_index = tail.first().is_some_and(|s| s.parse::<usize>().is_ok());

    if let Ok(idx) = head.parse::<usize>() {
        if !target.is_array() {
            *target = Value::Array(Vec::new());
        }
        if let Value::Array(arr) = target {
            if idx < 10_000 {
                while arr.len() <= idx {
                    arr.push(Value::Null);
                }
                if tail.is_empty() {
                    arr[idx] = val;
                } else {
                    if arr[idx].is_null() {
                        arr[idx] = if next_is_index {
                            Value::Array(Vec::new())
                        } else {
                            Value::Object(Map::new())
                        };
                    }
                    insert_path(&mut arr[idx], tail, val);
                }
            }
        }
    } else {
        if !target.is_object() {
            *target = Value::Object(Map::new());
        }
        if let Value::Object(map) = target {
            if tail.is_empty() {
                map.insert(head.clone(), val);
            } else {
                let entry = map.entry(head.clone()).or_insert_with(|| {
                    if next_is_index {
                        Value::Array(Vec::new())
                    } else {
                        Value::Object(Map::new())
                    }
                });
                insert_path(entry, tail, val);
            }
        }
    }
}

fn value_kind(val: &Value) -> &'static str {
    match val {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn collect_sizes(
    val: &Value,
    path: &str,
    depth: usize,
    out: &mut Vec<(String, usize, &'static str)>,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    cancel.check()?;
    if depth > 6 {
        return Ok(());
    }
    let size = serde_json::to_string(val)
        .map_err(|e| ToolError::Execution(e.to_string()))?
        .len();
    out.push((path.to_owned(), size, value_kind(val)));

    match val {
        Value::Object(map) => {
            for (k, v) in map {
                let child = format!("{path}.{k}");
                collect_sizes(v, &child, depth + 1, out, cancel)?;
            }
        }
        Value::Array(arr) => {
            for (i, v) in arr.iter().take(20).enumerate() {
                let child = format!("{path}[{i}]");
                collect_sizes(v, &child, depth + 1, out, cancel)?;
            }
        }
        _ => {}
    }
    Ok(())
}
