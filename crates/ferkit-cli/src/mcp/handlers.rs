use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ferkit_core::{
    evaluate_assertions, parse_inline_assertion, AirlockOptions, AirlockVault, BinarySource,
    CancellationToken, GateReport, Pipeline, RecipeAssertion, RecipeOverride, SmartDetector,
    StepCapture, Tool, ToolCategory, ToolInput, ToolOptions, ToolOutput, ToolRegistry,
};
use serde_json::{json, Map, Value};
use zeroize::Zeroizing;

use super::io::{
    finalize_tool_output, optional_bool_arg, optional_string_arg, optional_string_arg_opt,
    reject_unknown_keys, require_string_arg, resolve_tool_input, tool_result_err, tool_result_ok,
};
use super::sandbox::{resolve_optional_output_path, write_atomic_with_summary};
use super::schema::build_tool_input_schema;
use super::session::{discover_allowed_recipes, find_recipe_by_name, rpc_err, CallContext};
use super::stdio::{emit_progress, SharedWriter};
use super::MAX_MCP_PAYLOAD_BYTES;

pub(super) fn handle_tool_call(
    req_id: Value,
    params: &Value,
    registry: &ToolRegistry,
    ctx: &CallContext,
    cancel: &CancellationToken,
    progress_writer: Option<&SharedWriter>,
) -> Value {
    let raw_name = match params.get("name").and_then(Value::as_str) {
        Some(n) => n,
        None => {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: missing `name` in tools/call",
            )
        }
    };

    let empty_map = Map::new();
    let args = match params.get("arguments") {
        None | Some(Value::Null) => &empty_map,
        Some(Value::Object(map)) => map,
        Some(_) => {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: `arguments` must be a JSON object",
            );
        }
    };

    let progress_token = params
        .get("_meta")
        .and_then(|m| m.get("progressToken"))
        .filter(|v| v.is_string() || v.is_number())
        .cloned();

    let emit_structured = ctx.emit_structured;

    if raw_name == "ferkit_search_tools" {
        return handle_search_tools(req_id, args, registry, ctx, emit_structured);
    }

    if raw_name == "ferkit_describe_tool" {
        return handle_describe_tool(req_id, args, registry, ctx, emit_structured);
    }

    if raw_name == "ferkit_list_recipes" {
        return handle_list_recipes(req_id, args, registry, ctx, emit_structured);
    }

    if raw_name == "ferkit_run" {
        return handle_router_run(
            req_id,
            args,
            registry,
            ctx,
            cancel,
            emit_structured,
            progress_writer,
            progress_token.as_ref(),
        );
    }

    if raw_name == "ferkit_pipeline" {
        return handle_pipeline_call(
            req_id,
            args,
            registry,
            ctx,
            cancel,
            emit_structured,
            progress_writer,
            progress_token.as_ref(),
        );
    }

    if raw_name == "ferkit_detect" {
        return handle_detect_call(req_id, args, registry, ctx, emit_structured);
    }

    if raw_name == "ferkit_airlock_seal" {
        return handle_airlock_seal(req_id, args, ctx, cancel, emit_structured);
    }

    if raw_name == "ferkit_airlock_apply" {
        return handle_airlock_apply(req_id, args, ctx, emit_structured);
    }

    let lookup_id = raw_name
        .strip_prefix("ferkit_")
        .unwrap_or(raw_name)
        .replace('_', "-");
    let Some(tool) = registry.get(&lookup_id) else {
        return rpc_err(req_id, -32602, format!("Unknown FerKit tool `{raw_name}`"));
    };
    if !ctx.category_allowed(tool.category()) {
        return rpc_err(
            req_id,
            -32602,
            format!(
                "Tool `{raw_name}` is excluded by active MCP category filter (`{}`)",
                tool.category().slug()
            ),
        );
    }

    let mut reserved: Vec<&str> = if tool.is_two_pane() {
        let mut r = vec!["left", "right"];
        if ctx.sandbox.has_read_access() {
            r.push("left_path");
            r.push("right_path");
        }
        r
    } else {
        let mut r = vec!["input"];
        if ctx.sandbox.has_read_access() {
            r.push("file_path");
            if tool.accepts_multi_file_manifest() {
                r.push("file_paths");
            }
            if tool.accepts_directory() {
                r.push("dir_path");
            }
        }
        r
    };
    if ctx.sandbox.has_write_access() {
        reserved.push("output_path");
    }

    let schema = tool.options_schema();
    let opts = match ToolOptions::from_json_object(&schema, args, &reserved) {
        Ok(o) => o,
        Err(err) => return rpc_err(req_id, -32602, format!("Invalid params: {err}")),
    };

    let output_path = match resolve_optional_output_path(args, &ctx.sandbox) {
        Ok(p) => p,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };

    let tool_input = match resolve_tool_input(tool.as_ref(), args, &ctx.sandbox) {
        Ok(inp) => inp,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };

    let start_msg = format!("Running {}", tool.id());
    emit_progress(progress_writer, progress_token.as_ref(), 0, 1, &start_msg);
    let exec_result = tool.execute(&tool_input, &opts, cancel);
    let end_msg = format!("Completed {}", tool.id());
    emit_progress(progress_writer, progress_token.as_ref(), 1, 1, &end_msg);

    let ext_hint = tool.output_extension(&opts);
    match exec_result {
        Ok(out) => finalize_tool_output(
            req_id,
            &out,
            output_path.as_deref(),
            Some(ext_hint),
            emit_structured,
        ),
        Err(err) => tool_result_err(req_id, err.to_string()),
    }
}

fn handle_list_recipes(
    req_id: Value,
    args: &Map<String, Value>,
    registry: &ToolRegistry,
    ctx: &CallContext,
    emit_structured: bool,
) -> Value {
    if let Err(msg) = reject_unknown_keys(args, &[]) {
        return rpc_err(req_id, -32602, msg);
    }
    let recipes = discover_allowed_recipes(
        ctx.recipes_dir.as_deref(),
        ctx.allowed_categories.as_deref(),
        registry,
    );
    let items: Vec<Value> = recipes
        .iter()
        .map(|r| {
            json!({
                "name": r.name,
                "description": r.description,
                "when_to_use": r.when_to_use,
                "inputs": r.inputs,
                "assertions": r.assertions,
                "steps": r.steps,
                "step_args": r.step_args,
                "recipe_expr": r.recipe_expr,
                "path": r.path.display().to_string(),
            })
        })
        .collect();
    let structured = Value::Array(items);
    let text = serde_json::to_string_pretty(&structured).unwrap_or_default();
    let out = ToolOutput::with_structured(text, structured);
    tool_result_ok(req_id, &out, None, emit_structured)
}

#[allow(clippy::too_many_arguments)]
fn handle_pipeline_call(
    req_id: Value,
    args: &Map<String, Value>,
    registry: &ToolRegistry,
    ctx: &CallContext,
    cancel: &CancellationToken,
    emit_structured: bool,
    progress_writer: Option<&SharedWriter>,
    progress_token: Option<&Value>,
) -> Value {
    let mut allowed = vec![
        "recipe",
        "recipe_name",
        "input",
        "left",
        "right",
        "overrides",
        "include_trace",
        "assertions",
        "skip_assertions",
    ];
    if ctx.sandbox.has_read_access() {
        allowed.push("file_path");
        allowed.push("left_path");
        allowed.push("right_path");
    }
    if ctx.sandbox.has_write_access() {
        allowed.push("output_path");
    }
    if let Err(msg) = reject_unknown_keys(args, &allowed) {
        return rpc_err(req_id, -32602, msg);
    }

    let inline_recipe = match optional_string_arg_opt(args, "recipe") {
        Ok(v) => v,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    let recipe_name = match optional_string_arg_opt(args, "recipe_name") {
        Ok(v) => v,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    if inline_recipe.is_some() && recipe_name.is_some() {
        return rpc_err(
            req_id,
            -32602,
            "Invalid params: `recipe` and `recipe_name` are mutually exclusive",
        );
    }

    let (recipe_expr, recipe_assertions) = match (inline_recipe, recipe_name) {
        (Some(expr), None) => (expr.to_owned(), Vec::new()),
        (None, Some(name)) => {
            let recipes = discover_allowed_recipes(
                ctx.recipes_dir.as_deref(),
                ctx.allowed_categories.as_deref(),
                registry,
            );
            match find_recipe_by_name(&recipes, name) {
                Some(r) => (r.recipe_expr.clone(), r.assertions.clone()),
                None => {
                    let available = recipes
                        .iter()
                        .map(|r| r.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    return rpc_err(
                        req_id,
                        -32602,
                        if available.is_empty() {
                            format!("Unknown project recipe `{name}` (no recipes discovered)")
                        } else {
                            format!("Unknown project recipe `{name}` (available: {available})")
                        },
                    );
                }
            }
        }
        (None, None) => {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: provide either `recipe` or `recipe_name`",
            );
        }
        (Some(_), Some(_)) => unreachable!(),
    };

    let include_trace = match optional_bool_arg(args, "include_trace") {
        Ok(b) => b,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    let skip_assertions = match optional_bool_arg(args, "skip_assertions") {
        Ok(b) => b,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };

    let inline_assertions: Vec<RecipeAssertion> = match args.get("assertions") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(arr)) => {
            let mut parsed = Vec::with_capacity(arr.len());
            for item in arr {
                let Some(spec) = item.as_str() else {
                    return rpc_err(
                        req_id,
                        -32602,
                        "Invalid params: every entry in `assertions` must be a string",
                    );
                };
                match parse_inline_assertion(spec) {
                    Ok(a) => parsed.push(a),
                    Err(err) => {
                        return rpc_err(req_id, -32602, format!("Invalid params: {err}"));
                    }
                }
            }
            parsed
        }
        Some(_) => {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: `assertions` must be an array of strings",
            );
        }
    };

    let output_path = match resolve_optional_output_path(args, &ctx.sandbox) {
        Ok(p) => p,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };

    let mut pipeline = match Pipeline::parse(&recipe_expr) {
        Ok(p) => p,
        Err(err) => return tool_result_err(req_id, err.to_string()),
    };

    // Enforce `--categories` policy on every step before executing anything.
    for (idx, step) in pipeline.steps().iter().enumerate() {
        if let Some(tool) = registry.get(&step.tool_id) {
            if !ctx.category_allowed(tool.category()) {
                return rpc_err(
                    req_id,
                    -32602,
                    format!(
                        "step #{} tool '{}' ({}) is disallowed by --categories policy",
                        idx + 1,
                        tool.id(),
                        tool.category().slug()
                    ),
                );
            }
        }
    }

    if let Some(ov_val) = args.get("overrides").filter(|v| !v.is_null()) {
        let Some(ov_map) = ov_val.as_object() else {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: `overrides` must be a JSON object",
            );
        };
        let mut parsed = Vec::with_capacity(ov_map.len());
        for (k, v) in ov_map {
            let val_str = match v {
                Value::String(s) => s.clone(),
                Value::Bool(b) => b.to_string(),
                Value::Number(n) => n.to_string(),
                _ => {
                    return rpc_err(
                        req_id,
                        -32602,
                        format!(
                            "Invalid params: override `{k}` must be a string, number, or boolean"
                        ),
                    );
                }
            };
            let spec = format!("{k}={val_str}");
            match RecipeOverride::parse(&spec) {
                Ok(ov) => parsed.push(ov),
                Err(err) => {
                    return rpc_err(req_id, -32602, format!("Invalid params: {err}"));
                }
            }
        }
        pipeline = match pipeline.with_option_overrides(registry, &parsed) {
            Ok(p) => p,
            Err(err) => return rpc_err(req_id, -32602, format!("Invalid params: {err}")),
        };
    }

    let first_tool = pipeline
        .steps()
        .first()
        .and_then(|step| registry.get(&step.tool_id));

    let initial_input = if let Some(tool) = first_tool.as_deref() {
        match resolve_tool_input(tool, args, &ctx.sandbox) {
            Ok(inp) => inp,
            Err(msg) => return rpc_err(req_id, -32602, msg),
        }
    } else {
        let input = match optional_string_arg(args, "input") {
            Ok(s) => s,
            Err(msg) => return rpc_err(req_id, -32602, msg),
        };
        ToolInput::from_text(input)
    };

    let step_ids: Vec<String> = pipeline.steps().iter().map(|s| s.tool_id.clone()).collect();
    let total_steps = step_ids.len().max(1);

    let rep = match pipeline.execute_with_progress(
        registry,
        &initial_input,
        cancel,
        StepCapture::Skip,
        |step_num| {
            let tool_label = step_ids
                .get(step_num.saturating_sub(1))
                .map_or("step", String::as_str);
            let msg = format!("Step {step_num}/{total_steps}: {tool_label}");
            emit_progress(progress_writer, progress_token, step_num, total_steps, &msg);
        },
    ) {
        Ok(rep) => rep,
        Err(err) => return tool_result_err(req_id, err.to_string()),
    };

    let gate_report: Option<GateReport> = if skip_assertions {
        None
    } else {
        let mut all_assertions = recipe_assertions;
        all_assertions.extend(inline_assertions);
        if all_assertions.is_empty() {
            None
        } else {
            match evaluate_assertions(&rep.final_output, &all_assertions) {
                Ok(report) => Some(report),
                Err(err) => return tool_result_err(req_id, err.to_string()),
            }
        }
    };

    if let Some(target) = output_path.as_deref() {
        let (bytes, mime): (std::borrow::Cow<'_, [u8]>, std::borrow::Cow<'_, str>) =
            if let Some((b, m)) = rep.final_output.resolved_binary() {
                (b, m)
            } else {
                (
                    std::borrow::Cow::Borrowed(rep.final_output.text.as_bytes()),
                    std::borrow::Cow::Borrowed("text/plain; charset=utf-8"),
                )
            };
        return match write_atomic_with_summary(target, bytes.as_ref(), mime.as_ref()) {
            Ok(mut summary) => {
                if include_trace {
                    summary["trace"] = json!({
                        "total_duration_us": rep.total_duration_us,
                        "steps": rep.steps,
                    });
                }
                if let Some(ref gate) = gate_report {
                    summary["gate"] = serde_json::to_value(gate).unwrap_or(Value::Null);
                }
                let mut text = serde_json::to_string_pretty(&summary).unwrap_or_default();
                if let Some(ref gate) = gate_report {
                    if !gate.passed {
                        text = format!("{}\n\n{text}", format_gate_failure_banner(gate));
                    }
                }
                let wrapped = ToolOutput::with_structured(text, summary);
                tool_result_ok(req_id, &wrapped, None, emit_structured)
            }
            Err(err) => tool_result_err(req_id, err),
        };
    }

    if include_trace || gate_report.is_some() {
        let mut out = rep.final_output;
        let base_payload = out
            .structured
            .clone()
            .unwrap_or_else(|| Value::String(out.text.clone()));
        let mut obj = Map::new();
        obj.insert("output".to_owned(), base_payload);
        if include_trace {
            obj.insert(
                "trace".to_owned(),
                json!({
                    "total_duration_us": rep.total_duration_us,
                    "steps": rep.steps,
                }),
            );
        }
        if let Some(ref gate) = gate_report {
            obj.insert(
                "gate".to_owned(),
                serde_json::to_value(gate).unwrap_or(Value::Null),
            );
            if !gate.passed {
                out.text = format!("{}\n\n{}", format_gate_failure_banner(gate), out.text);
            }
        }
        out.structured = Some(Value::Object(obj));
        return tool_result_ok(req_id, &out, None, emit_structured);
    }

    tool_result_ok(req_id, &rep.final_output, None, emit_structured)
}

fn handle_detect_call(
    req_id: Value,
    args: &Map<String, Value>,
    registry: &ToolRegistry,
    ctx: &CallContext,
    emit_structured: bool,
) -> Value {
    let mut allowed = vec!["input"];
    if ctx.sandbox.has_read_access() {
        allowed.push("file_path");
    }
    if let Err(msg) = reject_unknown_keys(args, &allowed) {
        return rpc_err(req_id, -32602, msg);
    }

    let input_inline = match optional_string_arg_opt(args, "input") {
        Ok(v) => v,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    let file_path_raw = match optional_string_arg_opt(args, "file_path") {
        Ok(v) => v,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };

    if input_inline.is_some() && file_path_raw.is_some() {
        return rpc_err(
            req_id,
            -32602,
            "Invalid params: `input` and `file_path` are mutually exclusive",
        );
    }

    let raw_matches = match (file_path_raw, input_inline) {
        (Some(raw_path), None) => {
            let path = match ctx.sandbox.resolve_read_path(raw_path) {
                Ok(p) => p,
                Err(msg) => return rpc_err(req_id, -32602, msg),
            };
            match SmartDetector::detect_file(registry, &path) {
                Ok(m) => m,
                Err(err) => return tool_result_err(req_id, err.to_string()),
            }
        }
        (None, Some(text)) => {
            if text.starts_with("data:") && text.contains(";base64,") {
                match BinarySource::from_inline(text) {
                    Ok(BinarySource::Bytes(bytes)) => SmartDetector::detect_bytes(registry, &bytes),
                    Ok(BinarySource::File(path)) => {
                        match SmartDetector::detect_file(registry, &path) {
                            Ok(m) => m,
                            Err(err) => return tool_result_err(req_id, err.to_string()),
                        }
                    }
                    Ok(_) => {
                        return tool_result_err(
                            req_id,
                            "Unsupported binary source variant".to_owned(),
                        );
                    }
                    Err(err) => return tool_result_err(req_id, err.to_string()),
                }
            } else {
                SmartDetector::detect(registry, text)
            }
        }
        (None, None) => {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: missing required argument `input`",
            );
        }
        (Some(_), Some(_)) => unreachable!(),
    };

    let matches: Vec<_> = raw_matches
        .into_iter()
        .filter(|m| ctx.category_allowed(m.category))
        .collect();
    let structured = serde_json::to_value(&matches).unwrap_or(Value::Null);
    let text = serde_json::to_string_pretty(&structured).unwrap_or_default();
    let out = ToolOutput::with_structured(text, structured);
    tool_result_ok(req_id, &out, None, emit_structured)
}

fn resolve_tool_ref(registry: &ToolRegistry, raw: &str) -> Option<Arc<dyn Tool>> {
    if let Some(tool) = registry.get(raw) {
        return Some(tool);
    }
    let normalized = raw.strip_prefix("ferkit_").unwrap_or(raw).replace('_', "-");
    registry.get(&normalized)
}

fn handle_search_tools(
    req_id: Value,
    args: &Map<String, Value>,
    registry: &ToolRegistry,
    ctx: &CallContext,
    emit_structured: bool,
) -> Value {
    if let Err(msg) = reject_unknown_keys(args, &["query", "category", "limit"]) {
        return rpc_err(req_id, -32602, msg);
    }
    let query = match optional_string_arg(args, "query") {
        Ok(s) => s.trim(),
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    let category_filter = match args.get("category") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(Value::String(s)) => match ToolCategory::from_slug(s) {
            Some(cat) => Some(cat),
            None => {
                let valid = ToolCategory::ALL
                    .iter()
                    .map(ToolCategory::slug)
                    .collect::<Vec<_>>()
                    .join(", ");
                return rpc_err(
                    req_id,
                    -32602,
                    format!("Invalid params: unknown category `{s}` (valid: {valid})"),
                );
            }
        },
        Some(_) => {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: `category` must be a string",
            )
        }
    };
    let limit = match args.get("limit") {
        None | Some(Value::Null) => 20usize,
        Some(v) => match v.as_i64() {
            Some(n) if (1..=200).contains(&n) => n as usize,
            _ => {
                return rpc_err(
                    req_id,
                    -32602,
                    "Invalid params: `limit` must be an integer between 1 and 200",
                );
            }
        },
    };

    let mut candidates = if query.is_empty() {
        registry.list().to_vec()
    } else {
        registry.search(query)
    };
    candidates.retain(|t| {
        ctx.category_allowed(t.category()) && category_filter.is_none_or(|cat| t.category() == cat)
    });
    candidates.truncate(limit);

    let supports_file_path = ctx.sandbox.has_read_access();
    let items: Vec<Value> = candidates
        .iter()
        .map(|t| {
            json!({
                "id": t.id(),
                "name": t.name(),
                "summary": t.summary(),
                "category": t.category().slug(),
                "aliases": t.aliases(),
                "is_two_pane": t.is_two_pane(),
                "accepts_empty_input": t.accepts_empty_input(),
                "accepts_binary_pair": t.accepts_binary_pair(),
                "accepts_directory": t.accepts_directory(),
                "accepts_multi_file_manifest": t.accepts_multi_file_manifest(),
                "supports_file_path": supports_file_path,
            })
        })
        .collect();
    let structured = Value::Array(items);
    let text = serde_json::to_string_pretty(&structured).unwrap_or_default();
    let out = ToolOutput::with_structured(text, structured);
    tool_result_ok(req_id, &out, None, emit_structured)
}

fn handle_describe_tool(
    req_id: Value,
    args: &Map<String, Value>,
    registry: &ToolRegistry,
    ctx: &CallContext,
    emit_structured: bool,
) -> Value {
    if let Err(msg) = reject_unknown_keys(args, &["tool"]) {
        return rpc_err(req_id, -32602, msg);
    }
    let raw_tool = match require_string_arg(args, "tool") {
        Ok(s) => s,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    let Some(tool) = resolve_tool_ref(registry, raw_tool) else {
        return rpc_err(req_id, -32602, format!("Unknown FerKit tool `{raw_tool}`"));
    };
    if !ctx.category_allowed(tool.category()) {
        return rpc_err(
            req_id,
            -32602,
            format!(
                "Tool `{}` is excluded by active MCP category filter (`{}`)",
                tool.id(),
                tool.category().slug()
            ),
        );
    }
    let options_detail: Vec<Value> = tool
        .options_schema()
        .into_iter()
        .map(|spec| {
            json!({
                "key": spec.key,
                "label": spec.label,
                "description": spec.description,
                "schema": spec.to_json_schema(),
            })
        })
        .collect();
    let structured = json!({
        "id": tool.id(),
        "mcp_name": format!("ferkit_{}", tool.id().replace('-', "_")),
        "name": tool.name(),
        "summary": tool.summary(),
        "category": tool.category().slug(),
        "is_two_pane": tool.is_two_pane(),
        "accepts_empty_input": tool.accepts_empty_input(),
        "accepts_binary_pair": tool.accepts_binary_pair(),
        "accepts_directory": tool.accepts_directory(),
        "accepts_multi_file_manifest": tool.accepts_multi_file_manifest(),
        "is_deterministic": tool.is_deterministic(),
        "aliases": tool.aliases(),
        "inputSchema": build_tool_input_schema(tool.as_ref(), &ctx.sandbox),
        "options": options_detail,
    });
    let text = serde_json::to_string_pretty(&structured).unwrap_or_default();
    let out = ToolOutput::with_structured(text, structured);
    tool_result_ok(req_id, &out, None, emit_structured)
}

#[allow(clippy::too_many_arguments)]
fn handle_router_run(
    req_id: Value,
    args: &Map<String, Value>,
    registry: &ToolRegistry,
    ctx: &CallContext,
    cancel: &CancellationToken,
    emit_structured: bool,
    progress_writer: Option<&SharedWriter>,
    progress_token: Option<&Value>,
) -> Value {
    let mut allowed = vec!["tool", "input", "left", "right", "options"];
    if ctx.sandbox.has_read_access() {
        allowed.push("file_path");
        allowed.push("file_paths");
        allowed.push("dir_path");
        allowed.push("left_path");
        allowed.push("right_path");
    }
    if ctx.sandbox.has_write_access() {
        allowed.push("output_path");
    }
    if let Err(msg) = reject_unknown_keys(args, &allowed) {
        return rpc_err(req_id, -32602, msg);
    }
    let raw_tool = match require_string_arg(args, "tool") {
        Ok(s) => s,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    let Some(tool) = resolve_tool_ref(registry, raw_tool) else {
        return rpc_err(req_id, -32602, format!("Unknown FerKit tool `{raw_tool}`"));
    };
    if !ctx.category_allowed(tool.category()) {
        return rpc_err(
            req_id,
            -32602,
            format!(
                "Tool `{}` is excluded by active MCP category filter (`{}`)",
                tool.id(),
                tool.category().slug()
            ),
        );
    }

    let empty_opts = Map::new();
    let opt_map = match args.get("options") {
        None | Some(Value::Null) => &empty_opts,
        Some(Value::Object(m)) => m,
        Some(_) => {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: `options` must be a JSON object",
            )
        }
    };

    let output_path = match resolve_optional_output_path(args, &ctx.sandbox) {
        Ok(p) => p,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };

    let tool_input = match resolve_tool_input(tool.as_ref(), args, &ctx.sandbox) {
        Ok(inp) => inp,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };

    let schema = tool.options_schema();
    let opts = match ToolOptions::from_json_object(&schema, opt_map, &[]) {
        Ok(o) => o,
        Err(err) => return rpc_err(req_id, -32602, format!("Invalid params: {err}")),
    };

    let start_msg = format!("Running {}", tool.id());
    emit_progress(progress_writer, progress_token, 0, 1, &start_msg);
    let exec_result = tool.execute(&tool_input, &opts, cancel);
    let end_msg = format!("Completed {}", tool.id());
    emit_progress(progress_writer, progress_token, 1, 1, &end_msg);

    let ext_hint = tool.output_extension(&opts);
    match exec_result {
        Ok(out) => finalize_tool_output(
            req_id,
            &out,
            output_path.as_deref(),
            Some(ext_hint),
            emit_structured,
        ),
        Err(err) => tool_result_err(req_id, err.to_string()),
    }
}

fn format_gate_failure_banner(gate: &GateReport) -> String {
    let failed: Vec<String> = gate
        .results
        .iter()
        .filter(|r| !r.passed)
        .map(|r| match &r.message {
            Some(msg) => format!("{} ({msg})", r.name),
            None => format!("{} (`{}` -> {})", r.name, r.expr, r.actual),
        })
        .collect();
    format!("[GATE FAILED] {}", failed.join("; "))
}

fn airlock_vault_dir() -> PathBuf {
    if let Ok(val) = std::env::var("FERKIT_AIRLOCK_DIR") {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("ferkit")
        .join("airlock")
}

fn validate_airlock_session_id(session_id: &str) -> Result<&str, String> {
    let len = session_id.len();
    if !(1..=64).contains(&len)
        || !session_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(
            "Invalid params: `session_id` must be 1..=64 ASCII `[A-Za-z0-9_-]` characters"
                .to_owned(),
        );
    }
    Ok(session_id)
}

fn generate_airlock_session_id() -> String {
    let rnd = AirlockVault::generate_key();
    format!("al_{}", hex::encode(&rnd[..8]))
}

fn ensure_airlock_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|err| {
        format!(
            "Failed to create airlock directory `{}`: {err}",
            dir.display()
        )
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn write_private_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "Airlock file path has no parent directory".to_owned())?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|err| format!("Failed to create temporary airlock file: {err}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tmp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|err| format!("Failed to set airlock file permissions: {err}"))?;
    }
    tmp.write_all(bytes)
        .map_err(|err| format!("Failed to write airlock file: {err}"))?;
    tmp.flush()
        .map_err(|err| format!("Failed to flush airlock file: {err}"))?;
    tmp.persist(path)
        .map_err(|err| format!("Failed to persist airlock file: {}", err.error))?;
    Ok(())
}

fn load_airlock_session(
    dir: &Path,
    session_id: &str,
) -> Result<(AirlockVault, Zeroizing<[u8; 32]>), String> {
    let vault_path = dir.join(format!("{session_id}.vault"));
    let key_path = dir.join(format!("{session_id}.key"));

    let key_hex = Zeroizing::new(
        fs::read_to_string(&key_path)
            .map_err(|err| format!("Airlock session `{session_id}` key not found: {err}"))?,
    );
    let key_bytes = Zeroizing::new(
        hex::decode(key_hex.trim())
            .map_err(|err| format!("Corrupted airlock key for `{session_id}`: {err}"))?,
    );
    if key_bytes.len() != 32 {
        return Err(format!("Corrupted airlock key length for `{session_id}`"));
    }
    let mut key = Zeroizing::new([0u8; 32]);
    key.copy_from_slice(&key_bytes);

    let vault_raw = fs::read_to_string(&vault_path)
        .map_err(|err| format!("Airlock session `{session_id}` vault not found: {err}"))?;
    let vault = AirlockVault::from_encrypted_json(&vault_raw, &key)
        .map_err(|err| format!("Failed to decrypt airlock vault `{session_id}`: {err}"))?;
    Ok((vault, key))
}

fn save_airlock_session(
    dir: &Path,
    session_id: &str,
    vault: &AirlockVault,
    key: &[u8; 32],
) -> Result<(), String> {
    ensure_airlock_dir(dir)?;
    let vault_path = dir.join(format!("{session_id}.vault"));
    let key_path = dir.join(format!("{session_id}.key"));
    let encrypted = vault
        .to_encrypted_json(key)
        .map_err(|err| format!("Failed to encrypt airlock vault `{session_id}`: {err}"))?;
    let key_hex = Zeroizing::new(hex::encode(key));
    write_private_atomic(&key_path, key_hex.as_bytes())?;
    write_private_atomic(&vault_path, encrypted.as_bytes())?;
    Ok(())
}

fn is_dotenv_filename(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name == ".env" || name.starts_with(".env."))
}

fn handle_airlock_seal(
    req_id: Value,
    args: &Map<String, Value>,
    ctx: &CallContext,
    cancel: &CancellationToken,
    emit_structured: bool,
) -> Value {
    if !ctx.category_allowed(ToolCategory::CryptoAuth) {
        return rpc_err(
            req_id,
            -32602,
            format!(
                "Tool `ferkit_airlock_seal` is excluded by active MCP category filter (`{}`)",
                ToolCategory::CryptoAuth.slug()
            ),
        );
    }

    let mut allowed = vec!["input", "session_id", "include_pii", "include_dotenv_keys"];
    if ctx.sandbox.has_read_access() {
        allowed.push("file_path");
    }
    if let Err(msg) = reject_unknown_keys(args, &allowed) {
        return rpc_err(req_id, -32602, msg);
    }

    let input_inline = match optional_string_arg_opt(args, "input") {
        Ok(v) => v,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    let file_path_raw = match optional_string_arg_opt(args, "file_path") {
        Ok(v) => v,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    if input_inline.is_some() && file_path_raw.is_some() {
        return rpc_err(
            req_id,
            -32602,
            "Invalid params: `input` and `file_path` are mutually exclusive",
        );
    }

    let (plaintext, is_dotenv_file): (Zeroizing<String>, bool) = match (file_path_raw, input_inline)
    {
        (Some(raw_path), None) => {
            let path = match ctx.sandbox.resolve_read_path(raw_path) {
                Ok(p) => p,
                Err(msg) => return rpc_err(req_id, -32602, msg),
            };
            if !path.is_file() {
                return rpc_err(
                    req_id,
                    -32602,
                    format!("Invalid params: `file_path` `{raw_path}` is not a regular file"),
                );
            }
            let file = match fs::File::open(&path) {
                Ok(f) => f,
                Err(err) => {
                    return tool_result_err(
                        req_id,
                        format!("Failed to open `file_path` `{}`: {err}", path.display()),
                    );
                }
            };
            let mut raw_bytes = Zeroizing::new(Vec::new());
            if let Err(err) = file
                .take(MAX_MCP_PAYLOAD_BYTES as u64 + 1)
                .read_to_end(&mut raw_bytes)
            {
                return tool_result_err(
                    req_id,
                    format!("Failed to read `file_path` `{}`: {err}", path.display()),
                );
            }
            if raw_bytes.len() > MAX_MCP_PAYLOAD_BYTES {
                return tool_result_err(
                    req_id,
                    "File exceeds the 6 MiB MCP payload limit".to_owned(),
                );
            }
            let text = match String::from_utf8(std::mem::take(&mut *raw_bytes)) {
                Ok(s) => Zeroizing::new(s),
                Err(err) => {
                    return tool_result_err(
                        req_id,
                        format!(
                            "Failed to decode `file_path` `{}` as UTF-8: {err}",
                            path.display()
                        ),
                    );
                }
            };
            (text, is_dotenv_filename(&path))
        }
        (None, Some(s)) => {
            if s.len() > MAX_MCP_PAYLOAD_BYTES {
                return tool_result_err(
                    req_id,
                    "Input exceeds the 6 MiB MCP payload limit".to_owned(),
                );
            }
            (Zeroizing::new(s.to_owned()), false)
        }
        (None, None) => {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: provide either `input` or `file_path`",
            );
        }
        (Some(_), Some(_)) => unreachable!(),
    };

    let include_pii = match optional_bool_arg(args, "include_pii") {
        Ok(b) => b,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    let include_dotenv_keys = match args.get("include_dotenv_keys") {
        None | Some(Value::Null) => is_dotenv_file,
        Some(Value::Bool(b)) => *b,
        Some(_) => {
            return rpc_err(
                req_id,
                -32602,
                "Invalid params: `include_dotenv_keys` must be a boolean",
            );
        }
    };

    let session_id = match optional_string_arg_opt(args, "session_id") {
        Ok(Some(raw_sid)) => match validate_airlock_session_id(raw_sid) {
            Ok(valid) => valid.to_owned(),
            Err(msg) => return rpc_err(req_id, -32602, msg),
        },
        Ok(None) => generate_airlock_session_id(),
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };

    let dir = airlock_vault_dir();
    let existing_vault_path = dir.join(format!("{session_id}.vault"));
    let (mut vault, key) = if existing_vault_path.exists() {
        match load_airlock_session(&dir, &session_id) {
            Ok(loaded) => loaded,
            Err(err) => return tool_result_err(req_id, err),
        }
    } else {
        (AirlockVault::new(), AirlockVault::generate_key())
    };

    let report = match vault.seal_text(
        plaintext.as_str(),
        &AirlockOptions {
            include_pii,
            include_dotenv_keys,
        },
        cancel,
    ) {
        Ok(r) => r,
        Err(err) => return tool_result_err(req_id, err.to_string()),
    };

    if let Err(err) = save_airlock_session(&dir, &session_id, &vault, &key) {
        return tool_result_err(req_id, err);
    }

    let structured = json!({
        "session_id": session_id,
        "sealed_text": report.sealed_text,
        "total_replacements": report.total_replacements,
        "unique_secrets": report.unique_secrets,
        "replacements": report.replacements,
    });
    let out = ToolOutput::with_structured(report.sealed_text, structured);
    tool_result_ok(req_id, &out, None, emit_structured)
}

fn handle_airlock_apply(
    req_id: Value,
    args: &Map<String, Value>,
    ctx: &CallContext,
    emit_structured: bool,
) -> Value {
    if !ctx.category_allowed(ToolCategory::CryptoAuth) {
        return rpc_err(
            req_id,
            -32602,
            format!(
                "Tool `ferkit_airlock_apply` is excluded by active MCP category filter (`{}`)",
                ToolCategory::CryptoAuth.slug()
            ),
        );
    }

    if let Err(msg) = reject_unknown_keys(args, &["session_id", "input", "output_path"]) {
        return rpc_err(req_id, -32602, msg);
    }

    let raw_sid = match require_string_arg(args, "session_id") {
        Ok(s) => s,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    let session_id = match validate_airlock_session_id(raw_sid) {
        Ok(valid) => valid,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    let input = match require_string_arg(args, "input") {
        Ok(s) => s,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };
    let raw_output_path = match require_string_arg(args, "output_path") {
        Ok(s) => s,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };

    // CRITICAL SECURITY INVARIANT: never return unsealed plaintext over MCP;
    // require a sandboxed `--allow-write-dir` output path.
    let target = match ctx.sandbox.resolve_write_path(raw_output_path) {
        Ok(p) => p,
        Err(msg) => return rpc_err(req_id, -32602, msg),
    };

    let dir = airlock_vault_dir();
    let (vault, _key) = match load_airlock_session(&dir, session_id) {
        Ok(loaded) => loaded,
        Err(err) => return tool_result_err(req_id, err),
    };

    let unseal = vault.unseal_text(input);
    let unsealed_text = Zeroizing::new(unseal.unsealed_text);

    match write_atomic_with_summary(
        &target,
        unsealed_text.as_bytes(),
        "text/plain; charset=utf-8",
    ) {
        Ok(mut summary) => {
            summary["session_id"] = json!(session_id);
            summary["restored_count"] = json!(unseal.restored_count);
            summary["unresolved_tokens"] = json!(unseal.unresolved_tokens);
            let text = serde_json::to_string_pretty(&summary).unwrap_or_default();
            let wrapped = ToolOutput::with_structured(text, summary);
            tool_result_ok(req_id, &wrapped, None, emit_structured)
        }
        Err(err) => tool_result_err(req_id, err),
    }
}
