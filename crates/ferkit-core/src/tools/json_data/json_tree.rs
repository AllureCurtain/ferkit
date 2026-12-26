//! JSON Tree browser, search, and RFC 6901 JSON Pointer editor.

use crate::{
    CancellationToken, OptionSpec, Tool, ToolCategory, ToolError, ToolInput, ToolOptions,
    ToolOutput, ToolResult, ToolSample,
};
use serde_json::{json, Value};

/// Tool for browsing, searching, and editing JSON nodes by JSON Pointer.
pub struct JsonTreeTool;

impl Tool for JsonTreeTool {
    fn id(&self) -> &'static str {
        "json-tree"
    }
    fn name(&self) -> &'static str {
        "JSON Tree Editor"
    }
    fn summary(&self) -> &'static str {
        "Browse, search and edit JSON nodes by JSON Pointer"
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }
    fn supports_json_tree(&self) -> bool {
        true
    }
    fn keywords(&self) -> &'static [&'static str] {
        &["tree", "pointer", "jsonpath", "edit", "search"]
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "action",
                "Action",
                "List children, read, search or edit a node",
                vec!["children", "get", "search", "replace", "add", "remove"],
                "children",
            ),
            OptionSpec::text_opt(
                "pointer",
                "JSON Pointer",
                "RFC 6901 pointer, empty for the root",
                "",
            )
            .as_wide(),
            OptionSpec::text_opt(
                "query",
                "Search",
                "Case-insensitive text in keys or scalar values",
                "",
            ),
            OptionSpec::text_opt(
                "value_json",
                "JSON Value",
                "JSON value for add or replace",
                "null",
            )
            .as_wide(),
            OptionSpec::int_opt(
                "offset",
                "Start Offset",
                "Skip matching nodes",
                0,
                Some(0),
                Some(10000000),
            ),
            OptionSpec::int_opt(
                "limit",
                "Row Limit",
                "Maximum rows to return",
                1000,
                Some(1),
                Some(100000),
            ),
            OptionSpec::int_opt(
                "expand_depth",
                "Expanded Levels",
                "Initial visible tree depth in the desktop editor",
                2,
                Some(0),
                Some(128),
            ),
        ]
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            "{\"a/b\":{\"~x\":[0,false]},\"name\":\"FerKit\"}",
        ))
    }
    fn syntax_languages(&self, _: &ToolOptions) -> (Option<&'static str>, Option<&'static str>) {
        (Some("json"), Some("json"))
    }
    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let mut doc: Value = serde_json::from_str(&input.try_borrow_text()?).map_err(invalid)?;
        let pointer = options.get_str("pointer", "");
        let action = options.get_str("action", "children");
        let value = match action {
            "add" | "replace" | "remove" => {
                let mut op = json!({"op":action,"path":pointer});
                if action != "remove" {
                    op["value"] = serde_json::from_str(options.get_str("value_json", "null"))
                        .map_err(invalid)?;
                }
                let patch: json_patch::Patch =
                    serde_json::from_value(json!([op])).map_err(invalid)?;
                json_patch::patch(&mut doc, &patch).map_err(invalid)?;
                doc
            }
            _ => {
                let node = doc
                    .pointer(pointer)
                    .ok_or_else(|| ToolError::InvalidInput(format!("No node at {pointer}")))?;
                if action == "get" {
                    node.clone()
                } else {
                    let offset = options.get_i64("offset", 0).max(0) as usize;
                    let limit = options.get_i64("limit", 1000).clamp(1, 100000) as usize;
                    let query = options.get_str("query", "").to_lowercase();
                    let mut result = Vec::new();
                    let mut count = 0;
                    visit(
                        node,
                        pointer,
                        &path_for(&doc, pointer),
                        0,
                        cancel,
                        &mut |row| {
                            if row.depth == 0 {
                                return true;
                            }
                            if action == "search" && !row.label.to_lowercase().contains(&query) {
                                return true;
                            }
                            if count >= offset {
                                result.push(json!({"pointer":row.pointer,"jsonpath":row.path,"label":row.label,"children":row.children}));
                            }
                            count += 1;
                            result.len() < limit
                        },
                        if action == "search" { 128 } else { 1 },
                    )?;
                    Value::Array(result)
                }
            }
        };
        let text = serde_json::to_string_pretty(&value).map_err(invalid)?;
        Ok(if text.len() <= 512 * 1024 {
            ToolOutput::with_structured(text, value)
        } else {
            ToolOutput::text(text)
        })
    }
}

fn invalid(e: impl std::fmt::Display) -> ToolError {
    ToolError::InvalidInput(e.to_string())
}
fn path_for(doc: &Value, pointer: &str) -> String {
    let mut path = String::from("$");
    let mut node = doc;
    for part in pointer.split('/').skip(1) {
        let key = part.replace("~1", "/").replace("~0", "~");
        if node.is_array() {
            path.push_str(&format!("[{key}]"));
        } else {
            path.push_str(&format!("[{}]", json!(key)));
        }
        if let Some(child) = node.pointer(&format!("/{part}")) {
            node = child;
        }
    }
    path
}

/// Flattened navigation metadata. Values stay in the document and are resolved on demand.
#[derive(Debug)]
pub struct TreeRow {
    /// RFC 6901 JSON Pointer addressing this node.
    pub pointer: String,
    /// JSONPath expression corresponding to this node.
    pub path: String,
    /// Compact display label containing the node key and value preview.
    pub label: String,
    /// Zero-based nesting depth of this node relative to the root.
    pub depth: usize,
    /// Number of direct child elements for arrays and objects (`0` for scalars).
    pub children: usize,
}

/// Flattens a JSON document into bounded [`TreeRow`] navigation entries.
///
/// # Errors
///
/// Returns [`ToolError::Cancelled`] if `cancel` is triggered during traversal, or
/// [`ToolError::InvalidInput`] if the tree exceeds the preview row or byte budget.
pub fn tree_rows(doc: &Value, cancel: &CancellationToken) -> ToolResult<Vec<TreeRow>> {
    let mut rows = Vec::new();
    let mut size = 0;
    let complete = visit(
        doc,
        "",
        "$",
        0,
        cancel,
        &mut |row| {
            size += row.pointer.len() + row.path.len() + row.label.len();
            if rows.len() >= 200_000 || size > 32 * 1024 * 1024 {
                return false;
            }
            rows.push(row);
            true
        },
        128,
    )?;
    if !complete {
        return Err(invalid(
            "Tree exceeds preview budget. Use a more specific pointer.",
        ));
    }
    Ok(rows)
}

fn visit(
    value: &Value,
    pointer: &str,
    path: &str,
    depth: usize,
    cancel: &CancellationToken,
    emit: &mut impl FnMut(TreeRow) -> bool,
    max_depth: usize,
) -> ToolResult<bool> {
    cancel.check()?;
    let name = pointer
        .rsplit('/')
        .next()
        .unwrap_or("")
        .replace("~1", "/")
        .replace("~0", "~");
    let (children, preview) = match value {
        Value::Array(a) => (a.len(), format!("[{}]", a.len())),
        Value::Object(m) => (m.len(), format!("{{{}}}", m.len())),
        Value::String(s) => (0, format!("{:?}", s.chars().take(200).collect::<String>())),
        _ => (0, value.to_string()),
    };
    if !emit(TreeRow {
        pointer: pointer.into(),
        path: path.into(),
        label: format!("{name}: {preview}"),
        depth,
        children,
    }) {
        return Ok(false);
    }
    if depth >= max_depth {
        return Ok(true);
    }
    match value {
        Value::Array(items) => {
            for (i, child) in items.iter().enumerate() {
                if !visit(
                    child,
                    &format!("{pointer}/{i}"),
                    &format!("{path}[{i}]"),
                    depth + 1,
                    cancel,
                    emit,
                    max_depth,
                )? {
                    return Ok(false);
                }
            }
        }
        Value::Object(map) => {
            for (key, child) in map {
                let segment = key.replace('~', "~0").replace('/', "~1");
                if !visit(
                    child,
                    &format!("{pointer}/{segment}"),
                    &format!("{path}[{}]", json!(key)),
                    depth + 1,
                    cancel,
                    emit,
                    max_depth,
                )? {
                    return Ok(false);
                }
            }
        }
        _ => {}
    }
    Ok(true)
}
