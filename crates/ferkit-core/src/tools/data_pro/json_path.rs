//! Offline JSONPath evaluator & path explorer (`json-path`).

use serde_json::{json, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput};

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
                .map(|(p, v)| format!("{p} = {}", serde_json::to_string(v).unwrap_or_default()))
                .collect();
            let structured = json!({
                "count": rows.len(),
                "paths": rows.iter().map(|(p, v)| json!({"path": p, "value": v})).collect::<Vec<_>>(),
            });
            return Ok(ToolOutput::with_structured(lines.join("\n"), structured));
        }

        let expr = options.get_str("expression", "$..*").trim();
        let tokens = parse_jsonpath(expr)?;
        let mut current: Vec<(String, &Value)> = vec![("$".to_owned(), &doc)];
        for tok in &tokens {
            cancel.check()?;
            current = eval_token(&current, tok, cancel)?;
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

#[derive(Debug, Clone)]
enum PathToken {
    Child(String),
    Wildcard,
    Recursive(Option<String>), // None => `..*`
    Index(isize),
    Slice(Option<isize>, Option<isize>, isize),
    Union(Vec<PathToken>),
    Filter(FilterExpr),
}

#[derive(Debug, Clone)]
enum FilterExpr {
    Exists(String),
    Compare {
        field: String,
        op: &'static str,
        rhs: Value,
    },
}

fn parse_jsonpath(expr: &str) -> ToolResult<Vec<PathToken>> {
    let s = expr.trim();
    if s.is_empty() {
        return Err(ToolError::InvalidOption {
            key: "expression".to_owned(),
            reason: "JSONPath expression is empty".to_owned(),
        });
    }
    let rest = if let Some(r) = s.strip_prefix('$') {
        r
    } else {
        s
    };
    let chars: Vec<char> = rest.chars().collect();
    let mut i = 0;
    let mut tokens = Vec::new();

    while i < chars.len() {
        if chars[i] == '.' {
            if i + 1 < chars.len() && chars[i + 1] == '.' {
                i += 2;
                if i < chars.len() && chars[i] == '*' {
                    i += 1;
                    tokens.push(PathToken::Recursive(None));
                } else if i < chars.len() && chars[i] == '[' {
                    tokens.push(PathToken::Recursive(None));
                } else {
                    let start = i;
                    while i < chars.len() && chars[i] != '.' && chars[i] != '[' {
                        i += 1;
                    }
                    let name: String = chars[start..i].iter().collect();
                    if name.is_empty() {
                        return Err(ToolError::InvalidOption {
                            key: "expression".to_owned(),
                            reason: "expected property name after `..`".to_owned(),
                        });
                    }
                    tokens.push(PathToken::Recursive(Some(name)));
                }
            } else {
                i += 1;
                if i < chars.len() && chars[i] == '*' {
                    i += 1;
                    tokens.push(PathToken::Wildcard);
                } else {
                    let start = i;
                    while i < chars.len() && chars[i] != '.' && chars[i] != '[' {
                        i += 1;
                    }
                    let name: String = chars[start..i].iter().collect();
                    if name.is_empty() {
                        return Err(ToolError::InvalidOption {
                            key: "expression".to_owned(),
                            reason: "expected property name after `.`".to_owned(),
                        });
                    }
                    tokens.push(PathToken::Child(name));
                }
            }
        } else if chars[i] == '[' {
            i += 1;
            let mut depth = 1usize;
            let mut in_quote: Option<char> = None;
            let start = i;
            while i < chars.len() && depth > 0 {
                let c = chars[i];
                if let Some(q) = in_quote {
                    if c == '\\' && i + 1 < chars.len() {
                        i += 2;
                        continue;
                    }
                    if c == q {
                        in_quote = None;
                    }
                } else if c == '\'' || c == '"' {
                    in_quote = Some(c);
                } else if c == '[' {
                    depth += 1;
                } else if c == ']' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                i += 1;
            }
            if depth != 0 {
                return Err(ToolError::InvalidOption {
                    key: "expression".to_owned(),
                    reason: "unclosed `[` in JSONPath".to_owned(),
                });
            }
            let inner: String = chars[start..i].iter().collect();
            i += 1; // skip ']'
            tokens.push(parse_bracket(&inner)?);
        } else {
            let start = i;
            while i < chars.len() && chars[i] != '.' && chars[i] != '[' {
                i += 1;
            }
            let name: String = chars[start..i].iter().collect();
            if !name.is_empty() {
                tokens.push(PathToken::Child(name));
            }
        }
    }

    Ok(tokens)
}

fn parse_bracket(inner: &str) -> ToolResult<PathToken> {
    let s = inner.trim();
    if s == "*" {
        return Ok(PathToken::Wildcard);
    }
    if let Some(filter_raw) = s.strip_prefix('?') {
        return Ok(PathToken::Filter(parse_filter(filter_raw.trim())?));
    }
    // Check top-level comma for union (outside quotes)
    let parts = split_top_level_commas(s);
    if parts.len() > 1 {
        let mut sub = Vec::new();
        for p in parts {
            sub.push(parse_bracket(p.trim())?);
        }
        return Ok(PathToken::Union(sub));
    }
    if (s.starts_with('\'') && s.ends_with('\'')) || (s.starts_with('"') && s.ends_with('"')) {
        let unquoted = &s[1..s.len().saturating_sub(1)];
        return Ok(PathToken::Child(
            unquoted.replace("\\'", "'").replace("\\\"", "\""),
        ));
    }
    if s.contains(':') {
        let segs: Vec<&str> = s.split(':').collect();
        if segs.len() > 3 {
            return Err(ToolError::InvalidOption {
                key: "expression".to_owned(),
                reason: format!("invalid slice `[{s}]`"),
            });
        }
        let start = if segs[0].trim().is_empty() {
            None
        } else {
            Some(
                segs[0]
                    .trim()
                    .parse::<isize>()
                    .map_err(|_| ToolError::InvalidOption {
                        key: "expression".to_owned(),
                        reason: format!("invalid slice start `{s}`"),
                    })?,
            )
        };
        let end = if segs[1].trim().is_empty() {
            None
        } else {
            Some(
                segs[1]
                    .trim()
                    .parse::<isize>()
                    .map_err(|_| ToolError::InvalidOption {
                        key: "expression".to_owned(),
                        reason: format!("invalid slice end `{s}`"),
                    })?,
            )
        };
        let step = if segs.len() == 3 && !segs[2].trim().is_empty() {
            segs[2]
                .trim()
                .parse::<isize>()
                .map_err(|_| ToolError::InvalidOption {
                    key: "expression".to_owned(),
                    reason: format!("invalid slice step `{s}`"),
                })?
        } else {
            1
        };
        if step == 0 {
            return Err(ToolError::InvalidOption {
                key: "expression".to_owned(),
                reason: "slice step cannot be 0".to_owned(),
            });
        }
        return Ok(PathToken::Slice(start, end, step));
    }
    if let Ok(idx) = s.parse::<isize>() {
        return Ok(PathToken::Index(idx));
    }
    Ok(PathToken::Child(s.to_owned()))
}

fn split_top_level_commas(s: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for c in s.chars() {
        if let Some(q) = quote {
            cur.push(c);
            if c == q {
                quote = None;
            }
        } else if c == '\'' || c == '"' {
            quote = Some(c);
            cur.push(c);
        } else if c == ',' {
            parts.push(cur);
            cur = String::new();
        } else {
            cur.push(c);
        }
    }
    parts.push(cur);
    parts
}

fn parse_filter(raw: &str) -> ToolResult<FilterExpr> {
    let s = raw
        .strip_prefix('(')
        .and_then(|x| x.strip_suffix(')'))
        .unwrap_or(raw)
        .trim();
    for op in ["==", "!=", ">=", "<=", ">", "<"] {
        if let Some((lhs, rhs)) = s.split_once(op) {
            let field = lhs
                .trim()
                .trim_start_matches('@')
                .trim_start_matches('.')
                .to_owned();
            let rhs_val = parse_filter_literal(rhs.trim());
            return Ok(FilterExpr::Compare {
                field,
                op,
                rhs: rhs_val,
            });
        }
    }
    let field = s
        .trim()
        .trim_start_matches('@')
        .trim_start_matches('.')
        .to_owned();
    if field.is_empty() {
        return Err(ToolError::InvalidOption {
            key: "expression".to_owned(),
            reason: format!("unsupported filter expression `{raw}`"),
        });
    }
    Ok(FilterExpr::Exists(field))
}

fn parse_filter_literal(s: &str) -> Value {
    if (s.starts_with('\'') && s.ends_with('\'')) || (s.starts_with('"') && s.ends_with('"')) {
        return Value::String(s[1..s.len().saturating_sub(1)].to_owned());
    }
    serde_json::from_str::<Value>(s).unwrap_or_else(|_| Value::String(s.to_owned()))
}

fn eval_token<'a>(
    nodes: &[(String, &'a Value)],
    tok: &PathToken,
    cancel: &CancellationToken,
) -> ToolResult<Vec<(String, &'a Value)>> {
    let mut out = Vec::new();
    for (path, val) in nodes {
        cancel.check()?;
        match tok {
            PathToken::Child(key) => {
                if let Value::Object(map) = val {
                    if let Some(child) = map.get(key) {
                        out.push((format_child_path(path, key), child));
                    }
                }
            }
            PathToken::Wildcard => match val {
                Value::Object(map) => {
                    for (k, v) in map {
                        out.push((format_child_path(path, k), v));
                    }
                }
                Value::Array(arr) => {
                    for (i, v) in arr.iter().enumerate() {
                        out.push((format!("{path}[{i}]"), v));
                    }
                }
                _ => {}
            },
            PathToken::Recursive(target) => {
                collect_recursive(path, val, target.as_deref(), &mut out, cancel)?;
            }
            PathToken::Index(idx) => {
                if let Value::Array(arr) = val {
                    let len = arr.len() as isize;
                    let resolved = if *idx < 0 { len + idx } else { *idx };
                    if resolved >= 0 && resolved < len {
                        let u = resolved as usize;
                        out.push((format!("{path}[{u}]"), &arr[u]));
                    }
                }
            }
            PathToken::Slice(start, end, step) => {
                if let Value::Array(arr) = val {
                    let len = arr.len() as isize;
                    if *step > 0 {
                        let s = start
                            .map(|x| if x < 0 { (len + x).max(0) } else { x.min(len) })
                            .unwrap_or(0);
                        let e = end
                            .map(|x| if x < 0 { (len + x).max(0) } else { x.min(len) })
                            .unwrap_or(len);
                        let mut cur = s;
                        while cur < e {
                            let u = cur as usize;
                            out.push((format!("{path}[{u}]"), &arr[u]));
                            cur += step;
                        }
                    } else {
                        let s = start
                            .map(|x| if x < 0 { len + x } else { x.min(len - 1) })
                            .unwrap_or(len - 1);
                        let e = end.map(|x| if x < 0 { len + x } else { x }).unwrap_or(-1);
                        let mut cur = s;
                        while cur > e && cur >= 0 {
                            let u = cur as usize;
                            if u < arr.len() {
                                out.push((format!("{path}[{u}]"), &arr[u]));
                            }
                            cur += step;
                        }
                    }
                }
            }
            PathToken::Union(sub_tokens) => {
                let single = [(path.clone(), *val)];
                for sub in sub_tokens {
                    out.extend(eval_token(&single, sub, cancel)?);
                }
            }
            PathToken::Filter(filter) => match val {
                Value::Array(arr) => {
                    for (i, item) in arr.iter().enumerate() {
                        if matches_filter(item, filter) {
                            out.push((format!("{path}[{i}]"), item));
                        }
                    }
                }
                Value::Object(map) => {
                    for (k, item) in map {
                        if matches_filter(item, filter) {
                            out.push((format_child_path(path, k), item));
                        }
                    }
                }
                _ => {}
            },
        }
    }
    Ok(out)
}

fn collect_recursive<'a>(
    path: &str,
    val: &'a Value,
    target: Option<&str>,
    out: &mut Vec<(String, &'a Value)>,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    cancel.check()?;
    match val {
        Value::Object(map) => {
            for (k, v) in map {
                let child_path = format_child_path(path, k);
                if target.is_none() || target == Some(k.as_str()) {
                    out.push((child_path.clone(), v));
                }
                collect_recursive(&child_path, v, target, out, cancel)?;
            }
        }
        Value::Array(arr) => {
            for (i, v) in arr.iter().enumerate() {
                let child_path = format!("{path}[{i}]");
                if target.is_none() {
                    out.push((child_path.clone(), v));
                }
                collect_recursive(&child_path, v, target, out, cancel)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn lookup_dotted<'a>(val: &'a Value, field: &str) -> Option<&'a Value> {
    let mut cur = val;
    for part in field.split('.') {
        cur = cur.as_object()?.get(part)?;
    }
    Some(cur)
}

fn matches_filter(item: &Value, filter: &FilterExpr) -> bool {
    match filter {
        FilterExpr::Exists(field) => match lookup_dotted(item, field) {
            Some(Value::Bool(b)) => *b,
            Some(Value::Null) | None => false,
            Some(_) => true,
        },
        FilterExpr::Compare { field, op, rhs } => {
            let Some(lhs) = lookup_dotted(item, field) else {
                return false;
            };
            match *op {
                "==" => lhs == rhs,
                "!=" => lhs != rhs,
                ">" => compare_values(lhs, rhs).is_some_and(|o| o.is_gt()),
                ">=" => compare_values(lhs, rhs).is_some_and(|o| o.is_ge()),
                "<" => compare_values(lhs, rhs).is_some_and(|o| o.is_lt()),
                "<=" => compare_values(lhs, rhs).is_some_and(|o| o.is_le()),
                _ => false,
            }
        }
    }
}

fn compare_values(a: &Value, b: &Value) -> Option<std::cmp::Ordering> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64()?.partial_cmp(&y.as_f64()?),
        (Value::String(x), Value::String(y)) => Some(x.cmp(y)),
        _ => None,
    }
}

fn format_child_path(parent: &str, key: &str) -> String {
    if key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
        && !key.is_empty()
    {
        format!("{parent}.{key}")
    } else {
        format!("{parent}['{}']", key.replace('\'', "\\'"))
    }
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
                enumerate_paths(v, &format_child_path(path, k), out, cancel)?;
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
