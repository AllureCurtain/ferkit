//! Offline JSON Schema validator (Draft 2020-12 / Draft-07 subset, `json-schema-validate`).

use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, Ipv6Addr};

use chrono::{DateTime, NaiveDate};
use regex::Regex;
use serde_json::{json, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput};
use crate::tools::data_more::json_diff::extract_pair;

const MAX_REF_DEPTH: usize = 32;

/// Validates a JSON document (left pane) against a JSON Schema (right pane).
pub struct JsonSchemaValidateTool;

impl Tool for JsonSchemaValidateTool {
    fn id(&self) -> &'static str {
        "json-schema-validate"
    }

    fn name(&self) -> &'static str {
        "JSON Schema Validator"
    }

    fn summary(&self) -> &'static str {
        "Validate a JSON instance (left) against a JSON Schema Draft 2020-12 / Draft-07 document (right)"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["schema-validate", "json-validate", "jsv"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "json", "schema", "validate", "draft-07", "2020-12", "linter",
        ]
    }

    fn is_two_pane(&self) -> bool {
        true
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::bool_opt(
                "check_format",
                "Validate Formats",
                "Check `format` assertions (`email`, `uri`, `uuid`, `ipv4`, `ipv6`, `date`, `date-time`, `hostname`)",
                true,
            ),
            OptionSpec::select_opt(
                "output",
                "Output Format",
                "Human-readable report or structured JSON",
                vec!["report", "json"],
                "report",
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
        let (instance_raw, schema_raw) = extract_pair(input)?;
        let instance: Value = serde_json::from_str(&instance_raw)
            .map_err(|e| ToolError::InvalidInput(format!("JSON instance parse error: {e}")))?;
        let schema: Value = serde_json::from_str(&schema_raw)
            .map_err(|e| ToolError::InvalidInput(format!("JSON Schema parse error: {e}")))?;

        let check_format = options.get_bool("check_format", true);
        let output = options.get_str("output", "report");

        let mut ctx = ValidationCtx {
            root_schema: &schema,
            check_format,
            regex_cache: HashMap::new(),
            cancel,
        };
        let mut errors = Vec::new();
        validate_node(&mut ctx, &instance, &schema, "$", 0, &mut errors)?;

        let valid = errors.is_empty();
        let structured = json!({
            "valid": valid,
            "error_count": errors.len(),
            "errors": errors,
        });

        let text = match output {
            "json" => serde_json::to_string_pretty(&structured)
                .map_err(|e| ToolError::Execution(e.to_string()))?,
            "report" => {
                if valid {
                    "VALID: JSON document conforms to the schema (0 errors).".to_owned()
                } else {
                    let mut lines = vec![
                        format!("INVALID: {} validation error(s) found:", errors.len()),
                        String::new(),
                    ];
                    for (i, err) in errors.iter().enumerate() {
                        lines.push(format!(
                            "{}. [{}] {} ({})",
                            i + 1,
                            err.path,
                            err.message,
                            err.keyword
                        ));
                    }
                    lines.join("\n")
                }
            }
            other => {
                return Err(ToolError::InvalidOption {
                    key: "output".to_owned(),
                    reason: format!("unsupported output `{other}`"),
                });
            }
        };

        Ok(ToolOutput::with_structured(text, structured))
    }
}

#[derive(serde::Serialize)]
struct ValidationIssue {
    path: String,
    keyword: String,
    message: String,
}

struct ValidationCtx<'a> {
    root_schema: &'a Value,
    check_format: bool,
    regex_cache: HashMap<String, Regex>,
    cancel: &'a CancellationToken,
}

impl<'a> ValidationCtx<'a> {
    fn get_regex(&mut self, pattern: &str) -> ToolResult<&Regex> {
        if !self.regex_cache.contains_key(pattern) {
            let re = Regex::new(pattern).map_err(|e| {
                ToolError::InvalidInput(format!("invalid schema regex `{pattern}`: {e}"))
            })?;
            self.regex_cache.insert(pattern.to_owned(), re);
        }
        Ok(&self.regex_cache[pattern])
    }
}

fn validate_node(
    ctx: &mut ValidationCtx<'_>,
    instance: &Value,
    schema: &Value,
    path: &str,
    depth: usize,
    errors: &mut Vec<ValidationIssue>,
) -> ToolResult<()> {
    ctx.cancel.check()?;
    if depth > MAX_REF_DEPTH {
        return Err(ToolError::InvalidInput(
            "JSON Schema `$ref` recursion limit exceeded".to_owned(),
        ));
    }

    match schema {
        Value::Bool(true) => return Ok(()),
        Value::Bool(false) => {
            errors.push(ValidationIssue {
                path: path.to_owned(),
                keyword: "false".to_owned(),
                message: "schema is `false`, rejecting all values".to_owned(),
            });
            return Ok(());
        }
        Value::Object(_) => {}
        _ => {
            return Err(ToolError::InvalidInput(
                "JSON Schema must be an object or boolean".to_owned(),
            ));
        }
    }

    let obj = schema.as_object().expect("checked object");

    // $ref resolution (internal JSON Pointer `#/...`)
    if let Some(Value::String(reference)) = obj.get("$ref") {
        let target = resolve_local_ref(ctx.root_schema, reference)?;
        validate_node(ctx, instance, target, path, depth + 1, errors)?;
    }

    // const
    if let Some(expected) = obj.get("const") {
        if instance != expected {
            errors.push(ValidationIssue {
                path: path.to_owned(),
                keyword: "const".to_owned(),
                message: format!("expected constant value {expected}"),
            });
        }
    }

    // enum
    if let Some(Value::Array(variants)) = obj.get("enum") {
        if !variants.iter().any(|v| v == instance) {
            errors.push(ValidationIssue {
                path: path.to_owned(),
                keyword: "enum".to_owned(),
                message: "value is not one of the allowed enum variants".to_owned(),
            });
        }
    }

    // type
    if let Some(type_spec) = obj.get("type") {
        let allowed: Vec<&str> = match type_spec {
            Value::String(s) => vec![s.as_str()],
            Value::Array(arr) => arr.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        if !allowed.is_empty() && !allowed.iter().any(|&t| matches_json_type(instance, t)) {
            errors.push(ValidationIssue {
                path: path.to_owned(),
                keyword: "type".to_owned(),
                message: format!(
                    "expected type {}, got {}",
                    allowed.join(" | "),
                    json_type_name(instance)
                ),
            });
        }
    }

    // Numeric constraints
    if let Some(num) = instance.as_f64() {
        if let Some(min) = obj.get("minimum").and_then(Value::as_f64) {
            if num < min {
                errors.push(ValidationIssue {
                    path: path.to_owned(),
                    keyword: "minimum".to_owned(),
                    message: format!("value {num} is less than minimum {min}"),
                });
            }
        }
        if let Some(max) = obj.get("maximum").and_then(Value::as_f64) {
            if num > max {
                errors.push(ValidationIssue {
                    path: path.to_owned(),
                    keyword: "maximum".to_owned(),
                    message: format!("value {num} exceeds maximum {max}"),
                });
            }
        }
        if let Some(ex_min) = obj.get("exclusiveMinimum").and_then(Value::as_f64) {
            if num <= ex_min {
                errors.push(ValidationIssue {
                    path: path.to_owned(),
                    keyword: "exclusiveMinimum".to_owned(),
                    message: format!("value {num} must be strictly greater than {ex_min}"),
                });
            }
        }
        if let Some(ex_max) = obj.get("exclusiveMaximum").and_then(Value::as_f64) {
            if num >= ex_max {
                errors.push(ValidationIssue {
                    path: path.to_owned(),
                    keyword: "exclusiveMaximum".to_owned(),
                    message: format!("value {num} must be strictly less than {ex_max}"),
                });
            }
        }
        if let Some(mult) = obj.get("multipleOf").and_then(Value::as_f64) {
            if mult > 0.0 {
                let quotient = num / mult;
                if (quotient - quotient.round()).abs() > 1e-9 {
                    errors.push(ValidationIssue {
                        path: path.to_owned(),
                        keyword: "multipleOf".to_owned(),
                        message: format!("value {num} is not a multiple of {mult}"),
                    });
                }
            }
        }
    }

    // String constraints
    if let Value::String(s) = instance {
        let char_len = s.chars().count();
        if let Some(min_len) = obj.get("minLength").and_then(Value::as_u64) {
            if (char_len as u64) < min_len {
                errors.push(ValidationIssue {
                    path: path.to_owned(),
                    keyword: "minLength".to_owned(),
                    message: format!(
                        "string length {char_len} is shorter than minLength {min_len}"
                    ),
                });
            }
        }
        if let Some(max_len) = obj.get("maxLength").and_then(Value::as_u64) {
            if (char_len as u64) > max_len {
                errors.push(ValidationIssue {
                    path: path.to_owned(),
                    keyword: "maxLength".to_owned(),
                    message: format!("string length {char_len} exceeds maxLength {max_len}"),
                });
            }
        }
        if let Some(Value::String(pat)) = obj.get("pattern") {
            let re = ctx.get_regex(pat)?;
            if !re.is_match(s) {
                errors.push(ValidationIssue {
                    path: path.to_owned(),
                    keyword: "pattern".to_owned(),
                    message: format!("string does not match pattern `{pat}`"),
                });
            }
        }
        if ctx.check_format {
            if let Some(Value::String(fmt)) = obj.get("format") {
                if let Some(reason) = validate_format(s, fmt) {
                    errors.push(ValidationIssue {
                        path: path.to_owned(),
                        keyword: "format".to_owned(),
                        message: format!("format `{fmt}` check failed: {reason}"),
                    });
                }
            }
        }
    }

    // Object constraints
    if let Value::Object(map) = instance {
        if let Some(min_p) = obj.get("minProperties").and_then(Value::as_u64) {
            if (map.len() as u64) < min_p {
                errors.push(ValidationIssue {
                    path: path.to_owned(),
                    keyword: "minProperties".to_owned(),
                    message: format!("object has {} properties, minimum is {min_p}", map.len()),
                });
            }
        }
        if let Some(max_p) = obj.get("maxProperties").and_then(Value::as_u64) {
            if (map.len() as u64) > max_p {
                errors.push(ValidationIssue {
                    path: path.to_owned(),
                    keyword: "maxProperties".to_owned(),
                    message: format!("object has {} properties, maximum is {max_p}", map.len()),
                });
            }
        }
        if let Some(Value::Array(req)) = obj.get("required") {
            for r in req.iter().filter_map(Value::as_str) {
                if !map.contains_key(r) {
                    errors.push(ValidationIssue {
                        path: path.to_owned(),
                        keyword: "required".to_owned(),
                        message: format!("missing required property `{r}`"),
                    });
                }
            }
        }

        let props = obj.get("properties").and_then(Value::as_object);
        let pattern_props = obj.get("patternProperties").and_then(Value::as_object);
        let additional = obj.get("additionalProperties");

        for (k, v) in map {
            let child_path = format!("{path}.{k}");
            let mut matched = false;
            if let Some(p_map) = props {
                if let Some(prop_schema) = p_map.get(k) {
                    matched = true;
                    validate_node(ctx, v, prop_schema, &child_path, depth + 1, errors)?;
                }
            }
            if let Some(pp_map) = pattern_props {
                for (pat, prop_schema) in pp_map {
                    let is_match = ctx.get_regex(pat)?.is_match(k);
                    if is_match {
                        matched = true;
                        validate_node(ctx, v, prop_schema, &child_path, depth + 1, errors)?;
                    }
                }
            }
            if !matched {
                if let Some(add_schema) = additional {
                    match add_schema {
                        Value::Bool(false) => {
                            errors.push(ValidationIssue {
                                path: child_path,
                                keyword: "additionalProperties".to_owned(),
                                message: format!("additional property `{k}` is not allowed"),
                            });
                        }
                        Value::Object(_) => {
                            validate_node(ctx, v, add_schema, &child_path, depth + 1, errors)?;
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    // Array constraints
    if let Value::Array(arr) = instance {
        if let Some(min_i) = obj.get("minItems").and_then(Value::as_u64) {
            if (arr.len() as u64) < min_i {
                errors.push(ValidationIssue {
                    path: path.to_owned(),
                    keyword: "minItems".to_owned(),
                    message: format!("array has {} items, minimum is {min_i}", arr.len()),
                });
            }
        }
        if let Some(max_i) = obj.get("maxItems").and_then(Value::as_u64) {
            if (arr.len() as u64) > max_i {
                errors.push(ValidationIssue {
                    path: path.to_owned(),
                    keyword: "maxItems".to_owned(),
                    message: format!("array has {} items, maximum is {max_i}", arr.len()),
                });
            }
        }
        if obj.get("uniqueItems").and_then(Value::as_bool) == Some(true) {
            let mut seen = HashSet::new();
            for (i, item) in arr.iter().enumerate() {
                let key = serde_json::to_string(item).unwrap_or_default();
                if !seen.insert(key) {
                    errors.push(ValidationIssue {
                        path: format!("{path}[{i}]"),
                        keyword: "uniqueItems".to_owned(),
                        message: "duplicate array element violates uniqueItems".to_owned(),
                    });
                }
            }
        }

        let mut prefix_count = 0usize;
        if let Some(Value::Array(prefix_schemas)) = obj.get("prefixItems") {
            prefix_count = prefix_schemas.len();
            for (i, sub) in prefix_schemas.iter().enumerate() {
                if let Some(item) = arr.get(i) {
                    validate_node(ctx, item, sub, &format!("{path}[{i}]"), depth + 1, errors)?;
                }
            }
        }

        if let Some(items_schema) = obj.get("items") {
            match items_schema {
                Value::Array(tuple_schemas) => {
                    for (i, sub) in tuple_schemas.iter().enumerate() {
                        if let Some(item) = arr.get(i) {
                            validate_node(
                                ctx,
                                item,
                                sub,
                                &format!("{path}[{i}]"),
                                depth + 1,
                                errors,
                            )?;
                        }
                    }
                }
                _ => {
                    for (i, item) in arr.iter().enumerate().skip(prefix_count) {
                        validate_node(
                            ctx,
                            item,
                            items_schema,
                            &format!("{path}[{i}]"),
                            depth + 1,
                            errors,
                        )?;
                    }
                }
            }
        }
    }

    // Combinators: allOf, anyOf, oneOf, not, if/then/else
    if let Some(Value::Array(all_of)) = obj.get("allOf") {
        for sub in all_of {
            validate_node(ctx, instance, sub, path, depth + 1, errors)?;
        }
    }

    if let Some(Value::Array(any_of)) = obj.get("anyOf") {
        let mut matched_any = false;
        for sub in any_of {
            let mut probe = Vec::new();
            validate_node(ctx, instance, sub, path, depth + 1, &mut probe)?;
            if probe.is_empty() {
                matched_any = true;
                break;
            }
        }
        if !matched_any {
            errors.push(ValidationIssue {
                path: path.to_owned(),
                keyword: "anyOf".to_owned(),
                message: "value did not match any subschema in `anyOf`".to_owned(),
            });
        }
    }

    if let Some(Value::Array(one_of)) = obj.get("oneOf") {
        let mut matches = 0usize;
        for sub in one_of {
            let mut probe = Vec::new();
            validate_node(ctx, instance, sub, path, depth + 1, &mut probe)?;
            if probe.is_empty() {
                matches += 1;
            }
        }
        if matches != 1 {
            errors.push(ValidationIssue {
                path: path.to_owned(),
                keyword: "oneOf".to_owned(),
                message: format!(
                    "expected value to match exactly 1 `oneOf` schema, matched {matches}"
                ),
            });
        }
    }

    if let Some(not_schema) = obj.get("not") {
        let mut probe = Vec::new();
        validate_node(ctx, instance, not_schema, path, depth + 1, &mut probe)?;
        if probe.is_empty() {
            errors.push(ValidationIssue {
                path: path.to_owned(),
                keyword: "not".to_owned(),
                message: "value matched disallowed `not` schema".to_owned(),
            });
        }
    }

    if let Some(if_schema) = obj.get("if") {
        let mut probe = Vec::new();
        validate_node(ctx, instance, if_schema, path, depth + 1, &mut probe)?;
        if probe.is_empty() {
            if let Some(then_schema) = obj.get("then") {
                validate_node(ctx, instance, then_schema, path, depth + 1, errors)?;
            }
        } else if let Some(else_schema) = obj.get("else") {
            validate_node(ctx, instance, else_schema, path, depth + 1, errors)?;
        }
    }

    Ok(())
}

fn resolve_local_ref<'a>(root: &'a Value, reference: &str) -> ToolResult<&'a Value> {
    if reference == "#" {
        return Ok(root);
    }
    let Some(pointer) = reference.strip_prefix('#') else {
        return Err(ToolError::InvalidInput(format!(
            "only local `#/...` JSON Schema `$ref` pointers are supported offline (got `{reference}`)"
        )));
    };
    root.pointer(pointer).ok_or_else(|| {
        ToolError::InvalidInput(format!(
            "unresolved local JSON Schema `$ref`: `{reference}`"
        ))
    })
}

fn matches_json_type(v: &Value, expected: &str) -> bool {
    match expected {
        "null" => v.is_null(),
        "boolean" => v.is_boolean(),
        "string" => v.is_string(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        "number" => v.is_number(),
        "integer" => {
            if v.is_i64() || v.is_u64() {
                true
            } else if let Some(f) = v.as_f64() {
                f.fract() == 0.0
            } else {
                false
            }
        }
        _ => true,
    }
}

fn json_type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(n) if n.is_i64() || n.is_u64() => "integer",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn validate_format(value: &str, fmt: &str) -> Option<&'static str> {
    match fmt {
        "email" => {
            let parts: Vec<&str> = value.split('@').collect();
            if parts.len() == 2
                && !parts[0].is_empty()
                && parts[1].contains('.')
                && !parts[1].starts_with('.')
                && !parts[1].ends_with('.')
                && !value.chars().any(char::is_whitespace)
            {
                None
            } else {
                Some("invalid email address")
            }
        }
        "uri" | "url" => url::Url::parse(value).err().map(|_| "invalid URI"),
        "uuid" => uuid::Uuid::parse_str(value).err().map(|_| "invalid UUID"),
        "ipv4" => value
            .parse::<Ipv4Addr>()
            .err()
            .map(|_| "invalid IPv4 address"),
        "ipv6" => value
            .parse::<Ipv6Addr>()
            .err()
            .map(|_| "invalid IPv6 address"),
        "date" => NaiveDate::parse_from_str(value, "%Y-%m-%d")
            .err()
            .map(|_| "expected YYYY-MM-DD"),
        "date-time" => DateTime::parse_from_rfc3339(value)
            .err()
            .map(|_| "expected RFC 3339 date-time"),
        "hostname" => {
            if !value.is_empty()
                && value.len() <= 253
                && value.split('.').all(|lbl| {
                    !lbl.is_empty()
                        && lbl.len() <= 63
                        && !lbl.starts_with('-')
                        && !lbl.ends_with('-')
                        && lbl.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
            {
                None
            } else {
                Some("invalid RFC 1123 hostname")
            }
        }
        _ => None,
    }
}
