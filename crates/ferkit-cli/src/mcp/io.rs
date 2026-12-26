use std::fs;
use std::path::Path;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use ferkit_core::{BinarySource, Tool, ToolInput, ToolOutput};
use serde_json::{json, Map, Value};

use super::sandbox::{write_atomic_with_summary, PathSandbox};
use super::session::rpc_ok;
use super::MAX_MCP_PAYLOAD_BYTES;

pub(super) fn require_string_arg<'a>(
    args: &'a Map<String, Value>,
    key: &str,
) -> Result<&'a str, String> {
    match args.get(key) {
        Some(Value::String(s)) => Ok(s.as_str()),
        Some(_) => Err(format!("Invalid params: `{key}` must be a string")),
        None => Err(format!("Invalid params: missing required argument `{key}`")),
    }
}

pub(super) fn optional_string_arg<'a>(
    args: &'a Map<String, Value>,
    key: &str,
) -> Result<&'a str, String> {
    match args.get(key) {
        None => Ok(""),
        Some(Value::String(s)) => Ok(s.as_str()),
        Some(_) => Err(format!("Invalid params: `{key}` must be a string")),
    }
}

pub(super) fn optional_string_arg_opt<'a>(
    args: &'a Map<String, Value>,
    key: &str,
) -> Result<Option<&'a str>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(format!("Invalid params: `{key}` must be a string")),
    }
}

pub(super) fn optional_bool_arg(args: &Map<String, Value>, key: &str) -> Result<bool, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("Invalid params: `{key}` must be a boolean")),
    }
}

pub(super) fn reject_unknown_keys(
    args: &Map<String, Value>,
    allowed: &[&str],
) -> Result<(), String> {
    for key in args.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("Invalid params: unknown argument `{key}`"));
        }
    }
    Ok(())
}

pub(super) fn resolve_tool_input(
    tool: &dyn Tool,
    args: &Map<String, Value>,
    sandbox: &PathSandbox,
) -> Result<ToolInput, String> {
    if tool.is_two_pane() {
        if args.contains_key("input")
            || args.contains_key("file_path")
            || args.contains_key("file_paths")
            || args.contains_key("dir_path")
        {
            return Err(
                "Invalid params: two-pane tool requires `left`/`right` (or `left_path`/`right_path`) instead of `input`"
                    .to_owned(),
            );
        }

        let left_inline = optional_string_arg_opt(args, "left")?;
        let left_path_raw = optional_string_arg_opt(args, "left_path")?;
        if left_inline.is_some() && left_path_raw.is_some() {
            return Err("Invalid params: `left` and `left_path` are mutually exclusive".to_owned());
        }

        let right_inline = optional_string_arg_opt(args, "right")?;
        let right_path_raw = optional_string_arg_opt(args, "right_path")?;
        if right_inline.is_some() && right_path_raw.is_some() {
            return Err(
                "Invalid params: `right` and `right_path` are mutually exclusive".to_owned(),
            );
        }

        let left_resolved = match left_path_raw {
            Some(raw) => Some(sandbox.resolve_read_path(raw)?),
            None => None,
        };
        let right_resolved = match right_path_raw {
            Some(raw) => Some(sandbox.resolve_read_path(raw)?),
            None => None,
        };

        if left_inline.is_none() && left_resolved.is_none() {
            return Err("Invalid params: missing required argument `left`".to_owned());
        }
        if right_inline.is_none() && right_resolved.is_none() {
            return Err("Invalid params: missing required argument `right`".to_owned());
        }

        if tool.accepts_binary_pair() {
            let left_src = match (left_resolved, left_inline) {
                (Some(path), _) => BinarySource::File(path),
                (None, Some(s)) => {
                    BinarySource::from_inline(s).map_err(|e| format!("Invalid params: {e}"))?
                }
                (None, None) => {
                    return Err("Invalid params: missing required argument `left`".to_owned());
                }
            };
            let right_src = match (right_resolved, right_inline) {
                (Some(path), _) => BinarySource::File(path),
                (None, Some(s)) => {
                    BinarySource::from_inline(s).map_err(|e| format!("Invalid params: {e}"))?
                }
                (None, None) => {
                    return Err("Invalid params: missing required argument `right`".to_owned());
                }
            };
            return Ok(ToolInput::BinaryPair {
                left: left_src,
                right: right_src,
            });
        }

        let left_text = match (left_resolved, left_inline) {
            (Some(path), _) => fs::read_to_string(&path).map_err(|err| {
                format!(
                    "Failed to read `left_path` `{}` as UTF-8 text: {err}",
                    path.display()
                )
            })?,
            (None, Some(s)) => s.to_owned(),
            (None, None) => {
                return Err("Invalid params: missing required argument `left`".to_owned());
            }
        };
        let right_text = match (right_resolved, right_inline) {
            (Some(path), _) => fs::read_to_string(&path).map_err(|err| {
                format!(
                    "Failed to read `right_path` `{}` as UTF-8 text: {err}",
                    path.display()
                )
            })?,
            (None, Some(s)) => s.to_owned(),
            (None, None) => {
                return Err("Invalid params: missing required argument `right`".to_owned());
            }
        };
        return Ok(ToolInput::from_pair(left_text, right_text));
    }

    // Single-pane tool
    if args.contains_key("left")
        || args.contains_key("right")
        || args.contains_key("left_path")
        || args.contains_key("right_path")
    {
        return Err(
            "Invalid params: single-pane tool accepts `input` (or sandboxed path) instead of `left`/`right`"
                .to_owned(),
        );
    }

    let input_inline = optional_string_arg_opt(args, "input")?;
    let file_path_raw = optional_string_arg_opt(args, "file_path")?;
    let dir_path_raw = optional_string_arg_opt(args, "dir_path")?;
    let file_paths_val = args.get("file_paths").filter(|v| !v.is_null());

    let provided_count = usize::from(input_inline.is_some())
        + usize::from(file_path_raw.is_some())
        + usize::from(dir_path_raw.is_some())
        + usize::from(file_paths_val.is_some());
    if provided_count > 1 {
        return Err(
            "Invalid params: `input`, `file_path`, `file_paths`, and `dir_path` are mutually exclusive"
                .to_owned(),
        );
    }

    if let Some(fp_val) = file_paths_val {
        if !tool.accepts_multi_file_manifest() {
            return Err(format!(
                "Invalid params: tool `{}` does not accept `file_paths`",
                tool.id()
            ));
        }
        let Some(arr) = fp_val.as_array() else {
            return Err("Invalid params: `file_paths` must be an array of strings".to_owned());
        };
        if arr.is_empty() {
            return Err("Invalid params: `file_paths` must not be empty".to_owned());
        }
        let mut resolved = Vec::with_capacity(arr.len());
        for item in arr {
            let Some(raw) = item.as_str() else {
                return Err(
                    "Invalid params: every entry in `file_paths` must be a string".to_owned(),
                );
            };
            let path = sandbox.resolve_read_path(raw)?;
            if !path.is_file() {
                return Err(format!(
                    "Invalid params: `file_paths` entry `{raw}` is not a regular file"
                ));
            }
            resolved.push(path);
        }
        return Ok(ToolInput::from_multi_file(resolved));
    }

    if let Some(raw_dir) = dir_path_raw {
        if !tool.accepts_directory() {
            return Err(format!(
                "Invalid params: tool `{}` does not accept `dir_path`",
                tool.id()
            ));
        }
        let path = sandbox.resolve_read_path(raw_dir)?;
        if !path.is_dir() {
            return Err(format!(
                "Invalid params: `dir_path` `{raw_dir}` is not a directory"
            ));
        }
        return Ok(ToolInput::from_directory(path));
    }

    if let Some(raw_file) = file_path_raw {
        let path = sandbox.resolve_read_path(raw_file)?;
        if path.is_dir() {
            if tool.accepts_directory() {
                return Ok(ToolInput::from_directory(path));
            }
            return Err(format!(
                "Invalid params: `file_path` `{raw_file}` points to a directory"
            ));
        }
        return Ok(ToolInput::from_file(path));
    }

    if let Some(s) = input_inline {
        return Ok(ToolInput::from_text(s));
    }

    if tool.accepts_empty_input() {
        Ok(ToolInput::from_text(""))
    } else {
        Err("Invalid params: missing required argument `input`".to_owned())
    }
}

pub(super) fn finalize_tool_output(
    req_id: Value,
    out: &ToolOutput,
    output_path: Option<&Path>,
    ext_hint: Option<&str>,
    emit_structured: bool,
) -> Value {
    if let Some(target) = output_path {
        let (bytes, mime): (std::borrow::Cow<'_, [u8]>, std::borrow::Cow<'_, str>) =
            if let Some((b, m)) = out.resolved_binary() {
                (b, m)
            } else {
                (
                    std::borrow::Cow::Borrowed(out.text.as_bytes()),
                    std::borrow::Cow::Borrowed("text/plain; charset=utf-8"),
                )
            };
        return match write_atomic_with_summary(target, bytes.as_ref(), mime.as_ref()) {
            Ok(summary) => {
                let text = serde_json::to_string_pretty(&summary).unwrap_or_default();
                let wrapped = ToolOutput::with_structured(text, summary);
                tool_result_ok(req_id, &wrapped, None, emit_structured)
            }
            Err(err) => tool_result_err(req_id, err),
        };
    }
    tool_result_ok(req_id, out, ext_hint, emit_structured)
}

fn mime_to_extension(mime: &str) -> &'static str {
    let base = mime.split(';').next().unwrap_or(mime).trim();
    match base {
        "application/pdf" => "pdf",
        "application/zip" => "zip",
        "application/x-tar" => "tar",
        "application/gzip" | "application/x-gzip" => "gz",
        "application/zstd" => "zst",
        "application/x-brotli" | "application/brotli" => "br",
        "text/csv" => "csv",
        "application/vnd.apache.parquet" | "application/x-parquet" => "parquet",
        "image/svg+xml" => "svg",
        "image/x-icon" | "image/vnd.microsoft.icon" => "ico",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => "xlsx",
        "application/vnd.oasis.opendocument.spreadsheet" => "ods",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "docx",
        "application/json" => "json",
        "text/plain" => "txt",
        _ => "bin",
    }
}

pub(super) fn tool_result_ok(
    req_id: Value,
    out: &ToolOutput,
    ext_hint: Option<&str>,
    emit_structured: bool,
) -> Value {
    let resolved_image = out
        .resolved_binary()
        .filter(|(_, mime)| mime.starts_with("image/"));

    let attachment = out
        .binary
        .as_ref()
        .filter(|b| !b.mime.starts_with("image/"));
    let content = if let Some(file) = attachment {
        if file.bytes.len() > MAX_MCP_PAYLOAD_BYTES {
            return tool_result_err(req_id, "File exceeds the 6 MiB MCP attachment limit".into());
        }
        let ext = ext_hint
            .map(str::trim)
            .filter(|e| !e.is_empty() && *e != "bin" && *e != "txt")
            .unwrap_or_else(|| mime_to_extension(&file.mime));
        let mut items = vec![json!({
            "type": "resource",
            "resource": {
                "uri": format!("ferkit://output/result.{ext}"),
                "mimeType": file.mime,
                "blob": STANDARD.encode(&file.bytes),
            }
        })];
        if !out.text.is_empty() && out.text.len() <= MAX_MCP_PAYLOAD_BYTES {
            items.push(json!({
                "type": "text",
                "text": out.text,
            }));
        }
        Value::Array(items)
    } else if let Some((bytes, mime)) = &resolved_image {
        if bytes.len() > MAX_MCP_PAYLOAD_BYTES {
            return tool_result_err(
                req_id,
                "Image exceeds the 6 MiB MCP attachment limit".into(),
            );
        }
        json!([
            {
                "type": "image",
                "data": STANDARD.encode(bytes.as_ref()),
                "mimeType": mime.as_ref()
            }
        ])
    } else {
        if out.text.len() > MAX_MCP_PAYLOAD_BYTES {
            return tool_result_err(req_id, "Output exceeds the 6 MiB MCP response limit".into());
        }
        json!([
            {
                "type": "text",
                "text": out.text
            }
        ])
    };

    let mut result = json!({
        "content": content,
        "isError": false
    });
    if emit_structured {
        let payload = if let Some((bytes, mime)) = &resolved_image {
            // Avoid duplicating large inline Base64 image blobs inside `structuredContent`
            // when the image is already transmitted as native MCP `ImageContent`.
            match out.structured.clone() {
                Some(Value::Object(mut map)) => {
                    map.remove("data_uri");
                    map.remove("base64");
                    map.remove("image_base64");
                    map.retain(|_, v| !v.as_str().is_some_and(|s| s.starts_with("data:image/")));
                    map.entry("mime_type".to_owned())
                        .or_insert_with(|| Value::String(mime.as_ref().to_owned()));
                    map.entry("byte_len".to_owned())
                        .or_insert_with(|| json!(bytes.len()));
                    map.insert(
                        "content_encoding".to_owned(),
                        Value::String("mcp_image_content".to_owned()),
                    );
                    Value::Object(map)
                }
                _ => json!({
                    "kind": "image",
                    "mime_type": mime.as_ref(),
                    "byte_len": bytes.len(),
                    "content_encoding": "mcp_image_content",
                }),
            }
        } else {
            out.structured
                .clone()
                .unwrap_or_else(|| Value::String(out.text.clone()))
        };
        result["structuredContent"] = json!({ "result": payload });
    }
    rpc_ok(req_id, result)
}

pub(super) fn tool_result_err(req_id: Value, message: String) -> Value {
    let mut item = Map::with_capacity(2);
    item.insert("type".to_owned(), Value::String("text".to_owned()));
    item.insert("text".to_owned(), Value::String(message));
    let mut result = Map::with_capacity(2);
    result.insert(
        "content".to_owned(),
        Value::Array(vec![Value::Object(item)]),
    );
    result.insert("isError".to_owned(), Value::Bool(true));
    rpc_ok(req_id, Value::Object(result))
}
