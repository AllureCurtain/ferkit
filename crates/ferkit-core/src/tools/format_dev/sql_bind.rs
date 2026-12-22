//! SQL Parameter Binder for MyBatis, JDBC (`?`), PostgreSQL (`$1`), and named `:param` (`sql-bind`).

use serde_json::{json, Map, Value};
use sqlformat::{format, FormatOptions, Indent, QueryParams};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Binds SQL query placeholders (`?`, `$1`, `:name`) with parameters from MyBatis logs
/// (`42(Integer), admin(String)`), JSON arrays, JSON objects, or comma-separated lines.
pub struct SqlBindTool;

impl Tool for SqlBindTool {
    fn id(&self) -> &'static str {
        "sql-bind"
    }

    fn name(&self) -> &'static str {
        "SQL Parameter Binder"
    }

    fn summary(&self) -> &'static str {
        "Bind SQL placeholders (?, $1, :param) with MyBatis logs, JSON arrays/objects, or value lists"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }

    fn is_two_pane(&self) -> bool {
        true
    }

    fn two_pane_labels(&self) -> (&'static str, &'static str, &'static str) {
        (
            "Parameterized SQL",
            "Parameters (MyBatis / JSON)",
            "Bound Executable SQL",
        )
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["mybatis-sql", "sql-params", "bind-sql"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "sql",
            "mybatis",
            "jdbc",
            "postgres",
            "prisma",
            "bind",
            "parameters",
            "placeholder",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        if sample.contains("Preparing:") && sample.contains("Parameters:") {
            return Confidence::new(0.96);
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::bool_opt(
            "format_sql",
            "Format Output SQL",
            "Pretty-print the bound SQL query with uppercase keywords",
            true,
        )]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (Some("sql"), Some("sql"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::pair("SELECT id, email, status FROM orders WHERE tenant_id = ? AND status = ? AND total_cents >= ? ORDER BY created_at DESC LIMIT ?", "42(Integer), paid(String), 1999(Long), 25(Integer)"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let format_sql = options.get_bool("format_sql", true);

        let (sql_raw, params_raw) = match input.try_borrow_pair()? {
            Some((l, r)) if !r.trim().is_empty() => (l.into_owned(), r.into_owned()),
            Some((l, _)) => extract_mybatis_log_pair(&l)?,
            None => {
                let single = input.try_borrow_text()?;
                extract_mybatis_log_pair(&single)?
            }
        };

        let sql_clean = strip_log_prefix(sql_raw.trim(), "Preparing:");
        let params_clean = strip_log_prefix(params_raw.trim(), "Parameters:");
        if sql_clean.is_empty() {
            return Err(ToolError::InvalidInput("input is empty".to_owned()));
        }

        let mut warnings = Vec::new();
        let (bound, count) = if params_clean.starts_with('{') {
            let val: Value = serde_json::from_str(&params_clean)
                .map_err(|e| ToolError::InvalidInput(format!("invalid JSON named params: {e}")))?;
            let map = val.as_object().ok_or_else(|| {
                ToolError::InvalidInput("expected JSON object for named params".into())
            })?;
            bind_named(&sql_clean, map, &mut warnings)?
        } else {
            let positional = parse_positional_params(&params_clean, &mut warnings)?;
            bind_positional(&sql_clean, &positional)?
        };

        let final_sql = if format_sql {
            format(
                &bound,
                &QueryParams::None,
                &FormatOptions {
                    indent: Indent::Spaces(2),
                    uppercase: Some(true),
                    lines_between_queries: 1,
                    ..FormatOptions::default()
                },
            )
        } else {
            bound
        };

        let structured = json!({
            "bound_parameters": count,
            "sql": final_sql,
            "warnings": warnings,
        });
        Ok(ToolOutput::with_structured(final_sql, structured))
    }
}

fn extract_mybatis_log_pair(text: &str) -> ToolResult<(String, String)> {
    let mut sql = None::<String>;
    let mut params = None::<String>;
    for line in text.lines() {
        if let Some(pos) = line.find("Preparing:") {
            sql = Some(line[pos + "Preparing:".len()..].trim().to_owned());
        } else if let Some(pos) = line.find("Parameters:") {
            params = Some(line[pos + "Parameters:".len()..].trim().to_owned());
        }
    }
    match (sql, params) {
        (Some(s), Some(p)) => Ok((s, p)),
        _ => Err(ToolError::InvalidInput(
            "provide SQL in left pane and parameters in right pane (or paste a full MyBatis `Preparing:` + `Parameters:` log)".into(),
        )),
    }
}

fn strip_log_prefix(s: &str, marker: &str) -> String {
    if let Some(idx) = s.find(marker) {
        s[idx + marker.len()..].trim().to_owned()
    } else {
        s.to_owned()
    }
}

#[derive(Debug, Clone)]
enum SqlLiteral {
    Null,
    Bool(bool),
    Number(String),
    Text(String),
}

impl SqlLiteral {
    fn to_sql(&self) -> String {
        match self {
            Self::Null => "NULL".to_owned(),
            Self::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
            Self::Number(n) if is_strict_numeric_literal(n) => n.clone(),
            Self::Number(n) => format!("'{}'", n.replace('\'', "''")),
            Self::Text(s) => format!("'{}'", s.replace('\'', "''")),
        }
    }
}

/// Matches `^[+-]?(\\d+(\\.\\d+)?|\\.\\d+)([eE][+-]?\\d+)?$` using ASCII digits only.
fn is_strict_numeric_literal(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let mut i = 0;
    if matches!(bytes[i], b'+' | b'-') {
        i += 1;
    }
    let int_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    let int_digits = i - int_start;
    let mut frac_digits = 0usize;
    let mut had_dot = false;
    if i < bytes.len() && bytes[i] == b'.' {
        had_dot = true;
        i += 1;
        let frac_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        frac_digits = i - frac_start;
    }
    let mantissa_ok = if had_dot {
        frac_digits > 0
    } else {
        int_digits > 0
    };
    if !mantissa_ok {
        return false;
    }
    if i < bytes.len() && matches!(bytes[i], b'e' | b'E') {
        i += 1;
        if i < bytes.len() && matches!(bytes[i], b'+' | b'-') {
            i += 1;
        }
        let exp_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp_start {
            return false;
        }
    }
    i == bytes.len()
}

fn looks_like_numeric_prefix(raw: &str) -> bool {
    let mut chars = raw.chars();
    match chars.next() {
        Some('+') | Some('-') => chars.next().is_some_and(|c| c.is_ascii_digit() || c == '.'),
        Some(c) => c.is_ascii_digit() || c == '.',
        None => false,
    }
}

fn value_to_sql_literal(
    v: &Value,
    context: Option<&str>,
    warnings: &mut Vec<String>,
) -> SqlLiteral {
    match v {
        Value::Null => SqlLiteral::Null,
        Value::Bool(b) => SqlLiteral::Bool(*b),
        Value::Number(n) => {
            let raw = n.to_string();
            if is_strict_numeric_literal(&raw) {
                SqlLiteral::Number(raw)
            } else {
                let label = context.unwrap_or("parameter");
                warnings.push(format!(
                    "{label}: invalid numeric literal `{raw}`; bound as quoted SQL string"
                ));
                SqlLiteral::Text(raw)
            }
        }
        Value::String(s) => SqlLiteral::Text(s.clone()),
        other => SqlLiteral::Text(other.to_string()),
    }
}

fn numeric_literal_or_downgrade(
    raw: String,
    index: usize,
    warnings: &mut Vec<String>,
) -> SqlLiteral {
    if is_strict_numeric_literal(&raw) {
        SqlLiteral::Number(raw)
    } else {
        warnings.push(format!(
            "parameter {index}: invalid numeric literal `{raw}`; bound as quoted SQL string"
        ));
        SqlLiteral::Text(raw)
    }
}

fn parse_positional_params(raw: &str, warnings: &mut Vec<String>) -> ToolResult<Vec<SqlLiteral>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('[') {
        let arr: Vec<Value> = serde_json::from_str(trimmed)
            .map_err(|e| ToolError::InvalidInput(format!("invalid JSON parameter array: {e}")))?;
        return Ok(arr
            .iter()
            .map(|v| value_to_sql_literal(v, None, warnings))
            .collect());
    }

    // Parse MyBatis `val(Type), val2(Type2)` or newline/comma separated values
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut paren_depth = 0usize;
    for c in trimmed.chars() {
        if let Some(q) = quote {
            cur.push(c);
            if c == q {
                quote = None;
            }
        } else if c == '\'' || c == '"' {
            quote = Some(c);
            cur.push(c);
        } else if c == '(' {
            paren_depth += 1;
            cur.push(c);
        } else if c == ')' {
            paren_depth = paren_depth.saturating_sub(1);
            cur.push(c);
        } else if (c == ',' || c == '\n') && paren_depth == 0 {
            let t = cur.trim();
            if !t.is_empty() {
                let index = tokens.len() + 1;
                tokens.push(parse_single_param(t, index, warnings));
            }
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    let t = cur.trim();
    if !t.is_empty() {
        let index = tokens.len() + 1;
        tokens.push(parse_single_param(t, index, warnings));
    }
    Ok(tokens)
}

fn parse_single_param(tok: &str, index: usize, warnings: &mut Vec<String>) -> SqlLiteral {
    let s = tok.trim();
    if s.eq_ignore_ascii_case("null") {
        return SqlLiteral::Null;
    }
    // Check MyBatis `value(TypeName)` suffix
    if let Some(open) = s.rfind('(') {
        if s.ends_with(')') && open > 0 {
            let val = s[..open].trim();
            let ty = s[open + 1..s.len() - 1].trim().to_ascii_lowercase();
            if matches!(
                ty.as_str(),
                "integer"
                    | "int"
                    | "long"
                    | "short"
                    | "byte"
                    | "double"
                    | "float"
                    | "bigdecimal"
                    | "biginteger"
                    | "number"
            ) {
                return numeric_literal_or_downgrade(val.to_owned(), index, warnings);
            }
            if ty == "boolean" || ty == "bool" {
                return SqlLiteral::Bool(val.eq_ignore_ascii_case("true") || val == "1");
            }
            if matches!(
                ty.as_str(),
                "string"
                    | "timestamp"
                    | "date"
                    | "time"
                    | "localdatetime"
                    | "localdate"
                    | "uuid"
                    | "varchar"
                    | "text"
            ) {
                return SqlLiteral::Text(val.to_owned());
            }
        }
    }

    if s.len() >= 2
        && ((s.starts_with('\'') && s.ends_with('\'')) || (s.starts_with('"') && s.ends_with('"')))
    {
        return SqlLiteral::Text(s[1..s.len() - 1].to_owned());
    }
    if s.eq_ignore_ascii_case("true") {
        return SqlLiteral::Bool(true);
    }
    if s.eq_ignore_ascii_case("false") {
        return SqlLiteral::Bool(false);
    }
    if is_strict_numeric_literal(s) {
        return SqlLiteral::Number(s.to_owned());
    }
    if s.parse::<i64>().is_ok() || s.parse::<f64>().is_ok() || looks_like_numeric_prefix(s) {
        warnings.push(format!(
            "parameter {index}: invalid numeric literal `{s}`; bound as quoted SQL string"
        ));
        return SqlLiteral::Text(s.to_owned());
    }
    SqlLiteral::Text(s.to_owned())
}

fn bind_positional(sql: &str, params: &[SqlLiteral]) -> ToolResult<(String, usize)> {
    let chars: Vec<char> = sql.chars().collect();
    let mut out = String::with_capacity(sql.len() + params.len() * 8);
    let mut i = 0;
    let mut q_idx = 0usize;
    let mut bound = 0usize;
    let mut in_single = false;
    let mut in_double = false;

    while i < chars.len() {
        let c = chars[i];
        if in_single {
            out.push(c);
            if c == '\'' {
                if i + 1 < chars.len() && chars[i + 1] == '\'' {
                    out.push('\'');
                    i += 2;
                    continue;
                }
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            out.push(c);
            if c == '"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        if c == '\'' {
            in_single = true;
            out.push(c);
            i += 1;
        } else if c == '"' {
            in_double = true;
            out.push(c);
            i += 1;
        } else if c == '?' {
            if let Some(lit) = params.get(q_idx) {
                out.push_str(&lit.to_sql());
                q_idx += 1;
                bound += 1;
            } else {
                out.push('?');
            }
            i += 1;
        } else if c == '$' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
            let start = i + 1;
            let mut end = start;
            while end < chars.len() && chars[end].is_ascii_digit() {
                end += 1;
            }
            let num_str: String = chars[start..end].iter().collect();
            if let Ok(n) = num_str.parse::<usize>() {
                if n >= 1 {
                    if let Some(lit) = params.get(n - 1) {
                        out.push_str(&lit.to_sql());
                        bound += 1;
                        i = end;
                        continue;
                    }
                }
            }
            out.push(c);
            i += 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    Ok((out, bound))
}

fn bind_named(
    sql: &str,
    params: &Map<String, Value>,
    warnings: &mut Vec<String>,
) -> ToolResult<(String, usize)> {
    let chars: Vec<char> = sql.chars().collect();
    let mut out = String::with_capacity(sql.len() + 64);
    let mut i = 0;
    let mut bound = 0usize;
    let mut in_single = false;

    while i < chars.len() {
        let c = chars[i];
        if in_single {
            out.push(c);
            if c == '\'' {
                if i + 1 < chars.len() && chars[i + 1] == '\'' {
                    out.push('\'');
                    i += 2;
                    continue;
                }
                in_single = false;
            }
            i += 1;
            continue;
        }
        if c == '\'' {
            in_single = true;
            out.push(c);
            i += 1;
            continue;
        }
        // Skip Postgres `::type` cast
        if c == ':' && i + 1 < chars.len() && chars[i + 1] == ':' {
            out.push_str("::");
            i += 2;
            continue;
        }
        if (c == ':' || c == '@')
            && i + 1 < chars.len()
            && (chars[i + 1].is_ascii_alphabetic() || chars[i + 1] == '_')
        {
            let start = i + 1;
            let mut end = start;
            while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '_') {
                end += 1;
            }
            let name: String = chars[start..end].iter().collect();
            if let Some(val) = params.get(&name) {
                let context = format!("named parameter `{name}`");
                out.push_str(&value_to_sql_literal(val, Some(&context), warnings).to_sql());
                bound += 1;
                i = end;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    Ok((out, bound))
}
