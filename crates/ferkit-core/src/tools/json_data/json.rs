//! JSON formatting, minification, key sorting, and `jaq` (jq-compatible) querying.

use std::io::Write;

use jaq_core::load::{Arena, File, Loader};
use jaq_core::{data, unwrap_valr, Compiler, Ctx, Vars};
use jaq_json::Val;
use serde_json::{Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Formats, minifies, validates, and optionally sorts keys of JSON documents.
pub struct JsonFormatTool;

impl Tool for JsonFormatTool {
    fn id(&self) -> &'static str {
        "json-format"
    }

    fn name(&self) -> &'static str {
        "JSON Formatter & Validator"
    }

    fn summary(&self) -> &'static str {
        "Format, minify, validate, and recursively sort keys of JSON payloads"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["json", "json-fmt"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["json", "prettify", "minify", "compact", "validate", "sort"]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        let looks_json = (s.starts_with('{') && (s.contains(':') || s.ends_with('}')))
            || (s.starts_with('[') && (s.contains('{') || s.contains(',') || s.ends_with(']')));
        if !looks_json {
            return Confidence::NONE;
        }
        if serde_json::from_str::<serde::de::IgnoredAny>(s).is_ok() {
            Confidence::new(0.92)
        } else if s.len() >= 1024 && looks_like_truncated_json_prefix(s) {
            // Sample prefix was truncated at the 64 KiB boundary on a valid large JSON stream.
            Confidence::new(0.85)
        } else {
            Confidence::NONE
        }
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "key_order",
                "Key Order",
                "Override sort_keys with natural or descending order",
                vec!["default", "natural", "descending", "natural-desc"],
                "default",
            ),
            OptionSpec::select_opt(
                "output_format",
                "Output Format",
                "JSON or JSON5 with identifier keys",
                vec!["json", "json5"],
                "json",
            ),
            OptionSpec::int_opt(
                "collapse_depth",
                "Collapse Depth",
                "Render nested values inline at this depth, zero disables folding",
                0,
                Some(0),
                Some(128),
            ),
            OptionSpec::int_opt(
                "indent",
                "Indent Spaces",
                "Number of spaces per indentation level (0 when minified)",
                2,
                Some(0),
                Some(8),
            ),
            OptionSpec::bool_opt(
                "minify",
                "Minify",
                "Emit compact single-line JSON with all optional whitespace removed",
                false,
            ),
            OptionSpec::bool_opt(
                "sort_keys",
                "Sort Keys",
                "Recursively sort all JSON object keys lexicographically",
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

    fn output_extension(&self, o: &ToolOptions) -> &'static str {
        if o.get_str("output_format", "") == "json5" {
            "json5"
        } else {
            "json"
        }
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            r#"{"name":"FerKit","engine":"GPUI","fast":true,"tools":["json","diff","jwt","mcp"]}"#,
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw_cow = input.try_borrow_text()?;
        let raw = raw_cow.as_ref();

        if raw.trim().is_empty() {
            return Err(ToolError::InvalidInput("empty JSON input".to_owned()));
        }

        let mut value: Value = serde_json::from_str(raw).map_err(|err| {
            ToolError::InvalidInput(format!(
                "JSON syntax error at line {}, column {}: {}",
                err.line(),
                err.column(),
                err
            ))
        })?;

        cancel.check()?;
        let sort_keys = options.get_bool("sort_keys", false);
        let order = options.get_str("key_order", "default");
        if sort_keys || order != "default" {
            value = sort_value_keys(value, order, cancel)?;
        }

        let minify = options.get_bool("minify", false);
        let indent = options.get_i64("indent", 2).clamp(0, 8) as usize;

        cancel.check()?;
        let depth = options.get_i64("collapse_depth", 0).max(0) as usize;
        let json5 = options.get_str("output_format", "json") == "json5";
        let formatted = if json5 || depth > 0 {
            let mut out = String::new();
            render_nested(
                &value,
                &mut out,
                0,
                if minify { 0 } else { indent },
                depth,
                json5,
                cancel,
            )?;
            out
        } else if minify || indent == 0 {
            serde_json::to_string(&value)
                .map_err(|e| ToolError::Execution(format!("JSON serialize error: {e}")))?
        } else if indent == 2 {
            serde_json::to_string_pretty(&value)
                .map_err(|e| ToolError::Execution(format!("JSON serialize error: {e}")))?
        } else {
            let indent_bytes = " ".repeat(indent);
            let mut buf = Vec::with_capacity(raw.len() + 128);
            let formatter = serde_json::ser::PrettyFormatter::with_indent(indent_bytes.as_bytes());
            let mut ser = serde_json::Serializer::with_formatter(&mut buf, formatter);
            serde::Serialize::serialize(&value, &mut ser)
                .map_err(|e| ToolError::Execution(format!("JSON serialize error: {e}")))?;
            String::from_utf8(buf)
                .map_err(|e| ToolError::Execution(format!("UTF-8 encode error: {e}")))?
        };

        // Avoid keeping a duplicate multi-megabyte JSON AST in memory for huge payloads.
        const MAX_STRUCTURED_JSON_BYTES: usize = 512 * 1024;
        if formatted.len() <= MAX_STRUCTURED_JSON_BYTES {
            Ok(ToolOutput::with_structured(formatted, value))
        } else {
            Ok(ToolOutput::text(formatted))
        }
    }
}

/// Checks whether a truncated prefix plausibly starts with valid JSON syntax rather than JS/code.
fn looks_like_truncated_json_prefix(s: &str) -> bool {
    let bytes = s.as_bytes();
    let mut i = 1usize; // skip leading `{` or `[`
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= bytes.len() {
        return false;
    }
    if bytes[0] == b'{' {
        bytes[i] == b'"' && s.contains("\":")
    } else {
        matches!(
            bytes[i],
            b'{' | b'[' | b'"' | b'-' | b'0'..=b'9' | b't' | b'f' | b'n'
        )
    }
}

fn sort_value_keys(value: Value, order: &str, cancel: &CancellationToken) -> ToolResult<Value> {
    cancel.check()?;
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> = map.into_iter().collect();
            entries.sort_by(|a, b| {
                if order.starts_with("natural") {
                    natural_cmp(&a.0, &b.0)
                } else {
                    a.0.cmp(&b.0)
                }
            });
            if matches!(order, "descending" | "natural-desc") {
                entries.reverse();
            }
            let mut sorted = Map::with_capacity(entries.len());
            for (k, v) in entries {
                sorted.insert(k, sort_value_keys(v, order, cancel)?);
            }
            Ok(Value::Object(sorted))
        }
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(sort_value_keys(item, order, cancel)?);
            }
            Ok(Value::Array(out))
        }
        other => Ok(other),
    }
}

/// Queries and transforms JSON using pure-Rust `jaq` (jq-compatible syntax).
pub struct JsonQueryTool;

impl Tool for JsonQueryTool {
    fn id(&self) -> &'static str {
        "json-query"
    }

    fn name(&self) -> &'static str {
        "JSON Query (jaq / jq)"
    }

    fn summary(&self) -> &'static str {
        "Filter and transform JSON documents with jq-compatible expressions via jaq"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["jq", "jaq"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["jq", "jaq", "jsonpath", "filter", "query", "select"]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::text_opt(
                "filter",
                "jq Filter",
                "jq expression evaluated against the input JSON document",
                ".",
            )
            .as_wide(),
            OptionSpec::bool_opt(
                "compact",
                "Compact Output",
                "Emit one compact JSON value per line instead of pretty-printed output",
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
        Some(ToolSample::single(
            r#"{"items":[{"name":"ferkit-core","ms":0.13},{"name":"ferkit-bench","ms":75.8}]}"#,
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let code = options.get_str("filter", ".");
        let compact = options.get_bool("compact", false);

        let jaq_input: Val = serde_json::from_str(&raw).map_err(|err| {
            ToolError::InvalidInput(format!(
                "JSON syntax error at line {}, column {}: {}",
                err.line(),
                err.column(),
                err
            ))
        })?;

        let arena = Arena::default();
        let defs = jaq_core::defs()
            .chain(jaq_std::defs())
            .chain(jaq_json::defs());
        let loader = Loader::new(defs);
        let modules = loader
            .load(&arena, File { path: (), code })
            .map_err(|errs| ToolError::InvalidOption {
                key: "filter".to_owned(),
                reason: format!("jq parse error: {errs:?}"),
            })?;

        let funs = jaq_core::funs()
            .chain(jaq_std::funs())
            .chain(jaq_json::funs());
        let filter = Compiler::default()
            .with_funs(funs)
            .compile(modules)
            .map_err(|errs| ToolError::InvalidOption {
                key: "filter".to_owned(),
                reason: format!("jq compile error: {errs:?}"),
            })?;

        cancel.check()?;
        let ctx = Ctx::<data::JustLut<Val>>::new(&filter.lut, Vars::new([]));
        let mut results: Vec<Value> = Vec::new();
        for item in filter.id.run((ctx, jaq_input)).map(unwrap_valr) {
            cancel.check()?;
            let val = item.map_err(|e| ToolError::Execution(format!("jq runtime error: {e}")))?;
            results.push(jaq_val_to_serde(&val));
        }

        let mut buf = Vec::new();
        for (idx, v) in results.iter().enumerate() {
            if idx > 0 {
                writeln!(&mut buf).ok();
            }
            let rendered = if compact {
                serde_json::to_string(v)
            } else {
                serde_json::to_string_pretty(v)
            }
            .map_err(|e| ToolError::Execution(e.to_string()))?;
            write!(&mut buf, "{rendered}").ok();
        }

        let text = String::from_utf8(buf).unwrap_or_default();
        let structured = if results.len() == 1 {
            results.into_iter().next().unwrap_or(Value::Null)
        } else {
            Value::Array(results)
        };
        Ok(ToolOutput::with_structured(text, structured))
    }
}

fn jaq_val_to_serde(val: &Val) -> Value {
    match val {
        Val::Null => Value::Null,
        Val::Bool(b) => Value::Bool(*b),
        Val::Num(n) => {
            let s = n.to_string();
            serde_json::from_str::<Value>(&s).unwrap_or(Value::String(s))
        }
        Val::TStr(bytes) | Val::BStr(bytes) => {
            Value::String(String::from_utf8_lossy(bytes).into_owned())
        }
        Val::Arr(items) => Value::Array(items.iter().map(jaq_val_to_serde).collect()),
        Val::Obj(map) => {
            let mut obj = Map::with_capacity(map.len());
            for (k, v) in map.iter() {
                let key = match k {
                    Val::TStr(b) | Val::BStr(b) => String::from_utf8_lossy(b).into_owned(),
                    other => other.to_string(),
                };
                obj.insert(key, jaq_val_to_serde(v));
            }
            Value::Object(obj)
        }
    }
}

fn natural_cmp(mut a: &str, mut b: &str) -> std::cmp::Ordering {
    while !a.is_empty() && !b.is_empty() {
        let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
        let (n, m) = (digits(a), digits(b));
        if n > 0 && m > 0 {
            let x = a[..n].trim_start_matches('0');
            let y = b[..m].trim_start_matches('0');
            let order = x
                .len()
                .cmp(&y.len())
                .then_with(|| x.cmp(y))
                .then_with(|| n.cmp(&m));
            if !order.is_eq() {
                return order;
            }
            a = &a[n..];
            b = &b[m..];
        } else {
            let mut x = a.chars();
            let mut y = b.chars();
            let order = x.next().cmp(&y.next());
            if !order.is_eq() {
                return order;
            }
            a = x.as_str();
            b = y.as_str();
        }
    }
    a.len().cmp(&b.len())
}

fn render_nested(
    value: &Value,
    out: &mut String,
    depth: usize,
    indent: usize,
    fold: usize,
    json5: bool,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    cancel.check()?;
    let indent = if fold > 0 && depth >= fold { 0 } else { indent };
    let newline = |out: &mut String, level: usize| {
        if indent > 0 {
            out.push('\n');
            out.push_str(&" ".repeat(indent * level));
        }
    };
    let (open, close) = if value.is_object() {
        ('{', '}')
    } else if value.is_array() {
        ('[', ']')
    } else {
        out.push_str(&value.to_string());
        return Ok(());
    };
    out.push(open);
    let mut first = true;
    let mut item = |key: Option<&str>, v: &Value| -> ToolResult<()> {
        if !first {
            out.push(',');
        }
        first = false;
        newline(out, depth + 1);
        if let Some(key) = key {
            if json5
                && key.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_' || c == '$')
                && key
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
            {
                out.push_str(key);
            } else {
                out.push_str(&Value::String(key.into()).to_string());
            }
            out.push(':');
            if indent > 0 {
                out.push(' ');
            }
        }
        render_nested(v, out, depth + 1, indent, fold, json5, cancel)
    };
    match value {
        Value::Object(m) => {
            for (k, v) in m {
                item(Some(k), v)?;
            }
        }
        Value::Array(a) => {
            for v in a {
                item(None, v)?;
            }
        }
        _ => {}
    }
    if !first {
        newline(out, depth);
    }
    out.push(close);
    Ok(())
}
