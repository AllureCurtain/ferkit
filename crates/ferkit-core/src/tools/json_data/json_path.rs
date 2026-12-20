//! Offline RFC 9535 JSONPath evaluator & path explorer (`json-path`).
//!
//! Expression evaluation is powered by the `serde_json_path` crate (RFC 9535); the
//! `list-paths` mode enumerates leaf paths in document order.

use serde_json::{json, Value};
use serde_json_path::{JsonPath, NormalizedPath};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Evaluates JSONPath expressions (`$.a.b[*].c`, `$..price`, `$[0:2]`, `$[?(@.price < 20)]`)
/// or enumerates every JSONPath in a JSON document.
pub struct JsonPathTool;

impl Tool for JsonPathTool {
    fn id(&self) -> &'static str {
        "json-path"
    }

    fn name(&self) -> &'static str {
        "JSONPath Evaluator & Explorer"
    }

    fn summary(&self) -> &'static str {
        "Query JSON documents with JSONPath (`$.items[*].name`, `$..id`, filters) or list all leaf paths"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["jsonpath", "jpath"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["json", "jsonpath", "query", "path", "filter", "rfc9535"]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Evaluate a JSONPath expression or list all paths in the document",
                vec!["evaluate", "list-paths"],
                "evaluate",
            ),
            OptionSpec::text_opt(
                "expression",
                "JSONPath Expression",
                "JSONPath query such as `$.store.book[*].title`, `$..price`, or `$.items[?(@.active == true)]`",
                "$..*",
            )
            .as_wide(),
            OptionSpec::bool_opt(
                "include_paths",
                "Include Paths",
                "Return `{path, value}` pairs alongside matched values",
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
        Some(ToolSample::single("{\"store\":{\"books\":[{\"title\":\"Programming Rust\",\"price\":49},{\"title\":\"Zero To Production\",\"price\":39},{\"title\":\"Designing Data-Intensive Apps\",\"price\":55}]}}"))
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
        let doc: Value = serde_json::from_str(&raw)
            .map_err(|e| ToolError::InvalidInput(format!("invalid JSON: {e}")))?;

        let mode = options.get_str("mode", "evaluate");
        let include_paths = options.get_bool("include_paths", false);

        if mode == "list-paths" {
            let mut rows = Vec::new();
            enumerate_paths(&doc, "$", &mut rows, cancel)?;
            let lines: Vec<String> = rows
                .iter()
                .map(|(p, v)| format!("{p} = {}", compact_json(v)))
                .collect();
            let structured = json!({
                "count": rows.len(),
                "paths": rows.iter().map(|(p, v)| json!({"path": p, "value": v})).collect::<Vec<_>>(),
            });
            return Ok(ToolOutput::with_structured(lines.join("\n"), structured));
        }

        let expr = options.get_str("expression", "$..*").trim();
        if expr.is_empty() {
            return Err(ToolError::InvalidOption {
                key: "expression".to_owned(),
                reason: "JSONPath expression is empty".to_owned(),
            });
        }
        let normalized = normalize_expression(expr);
        let path = JsonPath::parse(&normalized).map_err(|e| ToolError::InvalidOption {
            key: "expression".to_owned(),
            reason: format!("invalid JSONPath expression: {e}"),
        })?;

        let mut current: Vec<(String, &Value)> = Vec::new();
        for node in path.query_located(&doc).all() {
            cancel.check()?;
            current.push((format_normalized_path(node.location()), node.node()));
        }

        let result_val = if include_paths {
            Value::Array(
                current
                    .iter()
                    .map(|(p, v)| json!({"path": p, "value": v}))
                    .collect(),
            )
        } else {
            Value::Array(current.iter().map(|(_, v)| (*v).clone()).collect())
        };

        let text = serde_json::to_string_pretty(&result_val)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        let structured = json!({
            "expression": expr,
            "match_count": current.len(),
            "matches": result_val,
        });
        Ok(ToolOutput::with_structured(text, structured))
    }
}

/// Accepts historical shorthand without a leading `$` root (e.g. `store.books[0]`)
/// by mapping it onto the equivalent RFC 9535 root query.
fn normalize_expression(expr: &str) -> String {
    if expr.starts_with('$') {
        expr.to_owned()
    } else if expr.starts_with('[') || expr.starts_with('.') {
        format!("${expr}")
    } else {
        format!("$.{expr}")
    }
}

/// Renders a `serde_json_path` normalized path in the tool's historical dotted/bracketed style
/// (e.g. `$.store.books[0].title` instead of `$['store']['books'][0]['title']`).
fn format_normalized_path(location: &NormalizedPath<'_>) -> String {
    let mut out = String::from("$");
    for element in location.iter() {
        if let Some(name) = element.as_name() {
            out.push_str(&format_child_key(name));
        } else if let Some(index) = element.as_index() {
            out.push('[');
            out.push_str(&index.to_string());
            out.push(']');
        }
    }
    out
}

fn format_child_key(key: &str) -> String {
    if !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
    {
        format!(".{key}")
    } else {
        format!("['{}']", key.replace('\'', "\\'"))
    }
}

fn compact_json(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned())
}

fn enumerate_paths<'a>(
    val: &'a Value,
    path: &str,
    out: &mut Vec<(String, &'a Value)>,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    cancel.check()?;
    match val {
        Value::Object(map) if !map.is_empty() => {
            for (k, v) in map {
                enumerate_paths(v, &format!("{path}{}", format_child_key(k)), out, cancel)?;
            }
        }
        Value::Array(arr) if !arr.is_empty() => {
            for (i, v) in arr.iter().enumerate() {
                enumerate_paths(v, &format!("{path}[{i}]"), out, cancel)?;
            }
        }
        _ => out.push((path.to_owned(), val)),
    }
    Ok(())
}
