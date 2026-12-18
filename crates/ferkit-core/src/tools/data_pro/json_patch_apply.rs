//! RFC 6902 JSON Patch & RFC 7396 JSON Merge Patch applier (`json-patch-apply`).

use serde_json::{json, Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput};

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
        let mut doc: Value = serde_json::from_str(&left)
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

        let ops_applied = match effective {
            "rfc6902" => {
                let arr = patch.as_array().ok_or_else(|| {
                    ToolError::InvalidInput(
                        "RFC 6902 patch must be a JSON array of operations".into(),
                    )
                })?;
                for (idx, op) in arr.iter().enumerate() {
                    cancel.check()?;
                    apply_rfc6902_op(&mut doc, op)
                        .map_err(|e| ToolError::InvalidInput(format!("patch op #{idx}: {e}")))?;
                }
                arr.len()
            }
            "merge-patch" => {
                doc = apply_merge_patch(doc, patch, cancel)?;
                1
            }
            _ => 0,
        };

        let text = if indent == 0 {
            serde_json::to_string(&doc)
        } else if indent == 2 {
            serde_json::to_string_pretty(&doc)
        } else {
            let spaces = vec![b' '; indent];
            let mut buf = Vec::new();
            let fmt = serde_json::ser::PrettyFormatter::with_indent(&spaces);
            let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
            serde::Serialize::serialize(&doc, &mut ser)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            return Ok(ToolOutput::with_structured(
                String::from_utf8(buf).map_err(|e| ToolError::Execution(e.to_string()))?,
                json!({"mode": effective, "ops_applied": ops_applied, "result": doc}),
            ));
        }
        .map_err(|e| ToolError::Execution(e.to_string()))?;

        Ok(ToolOutput::with_structured(
            text,
            json!({"mode": effective, "ops_applied": ops_applied, "result": doc}),
        ))
    }
}

fn decode_pointer(ptr: &str) -> Result<Vec<String>, String> {
    if ptr.is_empty() {
        return Ok(Vec::new());
    }
    if !ptr.starts_with('/') {
        return Err(format!(
            "JSON Pointer `{ptr}` must be empty or start with `/`"
        ));
    }
    Ok(ptr[1..]
        .split('/')
        .map(|s| s.replace("~1", "/").replace("~0", "~"))
        .collect())
}

fn pointer_get<'a>(doc: &'a Value, tokens: &[String]) -> Option<&'a Value> {
    let mut cur = doc;
    for tok in tokens {
        match cur {
            Value::Object(map) => cur = map.get(tok)?,
            Value::Array(arr) => {
                let idx: usize = tok.parse().ok()?;
                cur = arr.get(idx)?;
            }
            _ => return None,
        }
    }
    Some(cur)
}

fn pointer_parent_mut<'a>(
    doc: &'a mut Value,
    tokens: &[String],
) -> Result<(&'a mut Value, String), String> {
    let (last, parents) = tokens
        .split_last()
        .ok_or_else(|| "operation path cannot be empty".to_owned())?;
    let mut cur = doc;
    for tok in parents {
        cur = match cur {
            Value::Object(map) => map
                .get_mut(tok)
                .ok_or_else(|| format!("missing object key `{tok}`"))?,
            Value::Array(arr) => {
                let idx: usize = tok
                    .parse()
                    .map_err(|_| format!("invalid array index `{tok}`"))?;
                arr.get_mut(idx)
                    .ok_or_else(|| format!("array index `{idx}` out of bounds"))?
            }
            _ => return Err(format!("cannot traverse primitive at `{tok}`")),
        };
    }
    Ok((cur, last.clone()))
}

fn apply_add(doc: &mut Value, tokens: &[String], value: Value) -> Result<(), String> {
    if tokens.is_empty() {
        *doc = value;
        return Ok(());
    }
    let (parent, key) = pointer_parent_mut(doc, tokens)?;
    match parent {
        Value::Object(map) => {
            map.insert(key, value);
            Ok(())
        }
        Value::Array(arr) => {
            if key == "-" {
                arr.push(value);
                return Ok(());
            }
            let idx: usize = key
                .parse()
                .map_err(|_| format!("invalid array index `{key}`"))?;
            if idx > arr.len() {
                return Err(format!("array index `{idx}` > len {}", arr.len()));
            }
            arr.insert(idx, value);
            Ok(())
        }
        _ => Err("target parent is neither object nor array".into()),
    }
}

fn apply_remove(doc: &mut Value, tokens: &[String]) -> Result<Value, String> {
    if tokens.is_empty() {
        return Err("cannot remove root document".into());
    }
    let (parent, key) = pointer_parent_mut(doc, tokens)?;
    match parent {
        Value::Object(map) => map
            .shift_remove(&key)
            .ok_or_else(|| format!("key `{key}` does not exist")),
        Value::Array(arr) => {
            let idx: usize = key
                .parse()
                .map_err(|_| format!("invalid array index `{key}`"))?;
            if idx >= arr.len() {
                return Err(format!("array index `{idx}` out of bounds"));
            }
            Ok(arr.remove(idx))
        }
        _ => Err("target parent is neither object nor array".into()),
    }
}

fn apply_rfc6902_op(doc: &mut Value, op_val: &Value) -> Result<(), String> {
    let obj = op_val
        .as_object()
        .ok_or_else(|| "each patch operation must be a JSON object".to_owned())?;
    let op = obj
        .get("op")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing string field `op`".to_owned())?;
    let path = obj
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing string field `path`".to_owned())?;
    let tokens = decode_pointer(path)?;

    match op {
        "add" => {
            let val = obj
                .get("value")
                .ok_or_else(|| "`add` requires `value`".to_owned())?
                .clone();
            apply_add(doc, &tokens, val)
        }
        "remove" => {
            let _ = apply_remove(doc, &tokens)?;
            Ok(())
        }
        "replace" => {
            let val = obj
                .get("value")
                .ok_or_else(|| "`replace` requires `value`".to_owned())?
                .clone();
            if tokens.is_empty() {
                *doc = val;
                return Ok(());
            }
            let (parent, key) = pointer_parent_mut(doc, &tokens)?;
            match parent {
                Value::Object(map) => {
                    if !map.contains_key(&key) {
                        return Err(format!("replace target `{key}` does not exist"));
                    }
                    map.insert(key, val);
                    Ok(())
                }
                Value::Array(arr) => {
                    let idx: usize = key
                        .parse()
                        .map_err(|_| format!("invalid array index `{key}`"))?;
                    if idx >= arr.len() {
                        return Err(format!("array index `{idx}` out of bounds"));
                    }
                    arr[idx] = val;
                    Ok(())
                }
                _ => Err("target parent is neither object nor array".into()),
            }
        }
        "move" => {
            let from = obj
                .get("from")
                .and_then(Value::as_str)
                .ok_or_else(|| "`move` requires `from`".to_owned())?;
            let from_tokens = decode_pointer(from)?;
            let moved = apply_remove(doc, &from_tokens)?;
            apply_add(doc, &tokens, moved)
        }
        "copy" => {
            let from = obj
                .get("from")
                .and_then(Value::as_str)
                .ok_or_else(|| "`copy` requires `from`".to_owned())?;
            let from_tokens = decode_pointer(from)?;
            let copied = pointer_get(doc, &from_tokens)
                .ok_or_else(|| format!("copy source `{from}` not found"))?
                .clone();
            apply_add(doc, &tokens, copied)
        }
        "test" => {
            let expected = obj
                .get("value")
                .ok_or_else(|| "`test` requires `value`".to_owned())?;
            let actual =
                pointer_get(doc, &tokens).ok_or_else(|| format!("test path `{path}` not found"))?;
            if actual == expected {
                Ok(())
            } else {
                Err(format!(
                    "test failed at `{path}`: expected {expected}, found {actual}"
                ))
            }
        }
        other => Err(format!("unknown RFC 6902 op `{other}`")),
    }
}

fn apply_merge_patch(target: Value, patch: Value, cancel: &CancellationToken) -> ToolResult<Value> {
    cancel.check()?;
    match patch {
        Value::Object(patch_map) => {
            let mut target_map = match target {
                Value::Object(m) => m,
                _ => Map::new(),
            };
            for (k, v) in patch_map {
                if v.is_null() {
                    target_map.shift_remove(&k);
                } else {
                    let existing = target_map.shift_remove(&k).unwrap_or(Value::Null);
                    let merged = apply_merge_patch(existing, v, cancel)?;
                    target_map.insert(k, merged);
                }
            }
            Ok(Value::Object(target_map))
        }
        other => Ok(other),
    }
}
