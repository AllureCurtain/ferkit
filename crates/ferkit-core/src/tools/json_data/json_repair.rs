//! Broken JSON / JSON5 / LLM output repair tool (`json-repair`).

use serde_json::{json, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Repairs malformed JSON, JSON5, Python dicts, and truncated LLM JSON outputs into strict RFC 8259 JSON.
pub struct JsonRepairTool;

impl Tool for JsonRepairTool {
    fn id(&self) -> &'static str {
        "json-repair"
    }

    fn name(&self) -> &'static str {
        "JSON / JSON5 Repair"
    }

    fn summary(&self) -> &'static str {
        "Repair broken JSON, JSON5, Python dicts, and truncated LLM responses into valid RFC 8259 JSON"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["jrepair", "json5", "fix-json"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "json", "json5", "repair", "fix", "llm", "broken", "trailing", "comma", "comments",
            "python", "dict",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        if s.len() < 4 {
            return Confidence::NONE;
        }
        let looks_fenced = s.contains("```json") || s.contains("```JSON");
        let starts_jsonish = s.starts_with('{') || s.starts_with('[');
        if !looks_fenced && !starts_jsonish {
            return Confidence::NONE;
        }
        // If already strict valid JSON, let `json-format` win without building a Value DOM.
        if starts_jsonish && serde_json::from_str::<serde::de::IgnoredAny>(s).is_ok() {
            return Confidence::NONE;
        }
        if looks_fenced
            || (starts_jsonish
                && (s.contains("//")
                    || s.contains("/*")
                    || s.contains('\'')
                    || s.contains("True")
                    || s.contains("False")
                    || s.contains("None")
                    || s.ends_with(",}")
                    || s.ends_with(",]")
                    || (!s.ends_with('}') && !s.ends_with(']'))))
        {
            return Confidence::new(0.84);
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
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
                "Output compact single-line JSON without whitespace",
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
        Some(ToolSample::single("```json\n{\n  // LLM / JSON5 dirty payload\n  user: 'yao',\n  active: True,\n  tags: ['rust', 'gpui',],\n  meta: None,\n}\n```"))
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

        let indent = options.get_i64("indent", 2).clamp(0, 8) as usize;
        let minify = options.get_bool("minify", false);

        let (repaired_str, fixes) = repair_json(&raw, cancel)?;
        let value: Value = serde_json::from_str(&repaired_str).map_err(|e| {
            ToolError::InvalidInput(format!(
                "could not fully repair JSON ({e}); partial candidate:\n{repaired_str}"
            ))
        })?;

        let formatted = format_json(&value, indent, minify)?;
        let structured = json!({
            "valid": true,
            "fixes_applied": fixes,
            "value": value,
        });
        Ok(ToolOutput::with_structured(formatted, structured))
    }
}

fn format_json(value: &Value, indent: usize, minify: bool) -> ToolResult<String> {
    if minify || indent == 0 {
        serde_json::to_string(value).map_err(|e| ToolError::Execution(e.to_string()))
    } else if indent == 2 {
        serde_json::to_string_pretty(value).map_err(|e| ToolError::Execution(e.to_string()))
    } else {
        let indent_bytes = vec![b' '; indent];
        let mut buf = Vec::new();
        let formatter = serde_json::ser::PrettyFormatter::with_indent(&indent_bytes);
        let mut ser = serde_json::Serializer::with_formatter(&mut buf, formatter);
        serde::Serialize::serialize(value, &mut ser)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        String::from_utf8(buf).map_err(|e| ToolError::Execution(e.to_string()))
    }
}

fn extract_fenced_or_trimmed(input: &str, fixes: &mut Vec<&'static str>) -> String {
    let trimmed = input.trim();
    // Strip markdown code fence if present
    if let Some(start_idx) = trimmed.find("```") {
        let after_open = &trimmed[start_idx + 3..];
        let body_start = after_open.find('\n').map(|i| i + 1).unwrap_or(0);
        let body = &after_open[body_start..];
        let extracted = match body.rfind("```") {
            Some(end_idx) => body[..end_idx].trim(),
            None => body.trim(),
        };
        if !extracted.is_empty() {
            fixes.push("stripped_markdown_fence");
            return extracted.to_owned();
        }
    }
    // Strip leading conversational prose before first `{` or `[` if clearly JSON-like
    if !trimmed.starts_with('{') && !trimmed.starts_with('[') && !trimmed.starts_with('"') {
        if let Some(pos) = trimmed.find(['{', '[']) {
            let prefix = trimmed[..pos].trim();
            if prefix.ends_with(':') || prefix.contains(' ') {
                fixes.push("stripped_leading_prose");
                return trimmed[pos..].to_owned();
            }
        }
    }
    trimmed.to_owned()
}

/// Pure-Rust recursive-descent lenient JSON/JSON5/Python-dict repair parser.
fn repair_json(input: &str, cancel: &CancellationToken) -> ToolResult<(String, Vec<&'static str>)> {
    let mut fixes = Vec::new();
    let cleaned = extract_fenced_or_trimmed(input, &mut fixes);
    let mut parser = RepairParser::new(&cleaned, cancel, &mut fixes);
    parser.skip_ws_and_comments();
    let val = parser.parse_value(0)?;
    let out = serde_json::to_string(&val).map_err(|e| ToolError::Execution(e.to_string()))?;
    fixes.sort_unstable();
    fixes.dedup();
    Ok((out, fixes))
}

struct RepairParser<'a> {
    chars: Vec<char>,
    pos: usize,
    cancel: &'a CancellationToken,
    fixes: &'a mut Vec<&'static str>,
}

impl<'a> RepairParser<'a> {
    fn new(src: &str, cancel: &'a CancellationToken, fixes: &'a mut Vec<&'static str>) -> Self {
        Self {
            chars: src.chars().collect(),
            pos: 0,
            cancel,
            fixes,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.chars.get(self.pos).copied()?;
        self.pos += 1;
        Some(ch)
    }

    fn skip_ws_and_comments(&mut self) {
        loop {
            while let Some(c) = self.peek() {
                if c.is_whitespace() || c == '\u{FEFF}' {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if self.peek() == Some('/') && self.peek_at(1) == Some('/') {
                self.fixes.push("stripped_line_comment");
                self.pos += 2;
                while let Some(c) = self.bump() {
                    if c == '\n' {
                        break;
                    }
                }
                continue;
            }
            if self.peek() == Some('#') {
                self.fixes.push("stripped_hash_comment");
                self.pos += 1;
                while let Some(c) = self.bump() {
                    if c == '\n' {
                        break;
                    }
                }
                continue;
            }
            if self.peek() == Some('/') && self.peek_at(1) == Some('*') {
                self.fixes.push("stripped_block_comment");
                self.pos += 2;
                while self.pos < self.chars.len() {
                    if self.peek() == Some('*') && self.peek_at(1) == Some('/') {
                        self.pos += 2;
                        break;
                    }
                    self.pos += 1;
                }
                continue;
            }
            break;
        }
    }

    fn parse_value(&mut self, depth: usize) -> ToolResult<Value> {
        self.cancel.check()?;
        if depth > 256 {
            return Err(ToolError::InvalidInput(
                "JSON nesting depth exceeded 256".into(),
            ));
        }
        self.skip_ws_and_comments();
        match self.peek() {
            Some('{') => self.parse_object(depth + 1),
            Some('[') => self.parse_array(depth + 1),
            Some('"') => Ok(Value::String(self.parse_string('"')?)),
            Some('\'') => {
                self.fixes.push("converted_single_quotes");
                Ok(Value::String(self.parse_string('\'')?))
            }
            Some('`') => {
                self.fixes.push("converted_backtick_string");
                Ok(Value::String(self.parse_string('`')?))
            }
            Some(c) if c == '-' || c == '+' || c == '.' || c.is_ascii_digit() => {
                self.parse_number()
            }
            Some(_) => self.parse_word_or_bare_string(),
            None => {
                self.fixes.push("filled_missing_value_with_null");
                Ok(Value::Null)
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> ToolResult<Value> {
        self.bump(); // '{'
        let mut map = serde_json::Map::new();
        loop {
            self.cancel.check()?;
            self.skip_ws_and_comments();
            match self.peek() {
                None => {
                    self.fixes.push("closed_truncated_object");
                    break;
                }
                Some('}') => {
                    self.bump();
                    break;
                }
                Some(',') => {
                    self.fixes.push("removed_extra_comma");
                    self.bump();
                    continue;
                }
                _ => {}
            }

            let key = match self.peek() {
                Some('"') => self.parse_string('"')?,
                Some('\'') => {
                    self.fixes.push("converted_single_quotes");
                    self.parse_string('\'')?
                }
                Some(_) => {
                    self.fixes.push("quoted_unquoted_key");
                    self.parse_unquoted_key()
                }
                None => break,
            };

            self.skip_ws_and_comments();
            if self.peek() == Some(':') {
                self.bump();
            } else if self.peek() == Some('=') {
                self.fixes.push("replaced_equals_with_colon");
                self.bump();
            } else if matches!(self.peek(), None | Some('}') | Some(',')) {
                self.fixes.push("filled_missing_value_with_null");
                map.insert(key, Value::Null);
                if self.peek() == Some(',') {
                    self.bump();
                }
                continue;
            } else {
                self.fixes.push("inserted_missing_colon");
            }

            self.skip_ws_and_comments();
            let val = if matches!(self.peek(), None | Some('}') | Some(',')) {
                self.fixes.push("filled_missing_value_with_null");
                Value::Null
            } else {
                self.parse_value(depth)?
            };
            map.insert(key, val);

            self.skip_ws_and_comments();
            match self.peek() {
                Some(',') => {
                    self.bump();
                    self.skip_ws_and_comments();
                    if self.peek() == Some('}') {
                        self.fixes.push("removed_trailing_comma");
                        self.bump();
                        break;
                    }
                }
                Some('}') => {
                    self.bump();
                    break;
                }
                None => {
                    self.fixes.push("closed_truncated_object");
                    break;
                }
                _ => {
                    self.fixes.push("inserted_missing_comma");
                }
            }
        }
        Ok(Value::Object(map))
    }

    fn parse_array(&mut self, depth: usize) -> ToolResult<Value> {
        self.bump(); // '['
        let mut items = Vec::new();
        loop {
            self.cancel.check()?;
            self.skip_ws_and_comments();
            match self.peek() {
                None => {
                    self.fixes.push("closed_truncated_array");
                    break;
                }
                Some(']') => {
                    self.bump();
                    break;
                }
                Some(',') => {
                    self.fixes.push("removed_extra_comma");
                    self.bump();
                    continue;
                }
                _ => {}
            }

            // A bare value can stop at a delimiter belonging to the enclosing object.
            let start = self.pos;
            let val = self.parse_value(depth)?;
            if self.pos == start {
                return Err(ToolError::InvalidInput(format!(
                    "unexpected delimiter in JSON array at character {}",
                    start + 1
                )));
            }
            items.push(val);

            self.skip_ws_and_comments();
            match self.peek() {
                Some(',') => {
                    self.bump();
                    self.skip_ws_and_comments();
                    if self.peek() == Some(']') {
                        self.fixes.push("removed_trailing_comma");
                        self.bump();
                        break;
                    }
                }
                Some(']') => {
                    self.bump();
                    break;
                }
                None => {
                    self.fixes.push("closed_truncated_array");
                    break;
                }
                _ => {
                    self.fixes.push("inserted_missing_comma");
                }
            }
        }
        Ok(Value::Array(items))
    }

    fn parse_string(&mut self, quote: char) -> ToolResult<String> {
        self.bump(); // opening quote
        let mut out = String::new();
        while let Some(c) = self.bump() {
            if c == quote {
                return Ok(out);
            }
            if c == '\\' {
                match self.bump() {
                    Some('"') => out.push('"'),
                    Some('\'') => out.push('\''),
                    Some('\\') => out.push('\\'),
                    Some('/') => out.push('/'),
                    Some('b') => out.push('\u{0008}'),
                    Some('f') => out.push('\u{000C}'),
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('\n') => {
                        // JSON5 line continuation
                        self.fixes.push("joined_multiline_string");
                    }
                    Some('u') => {
                        let mut hex_str = String::new();
                        for _ in 0..4 {
                            if let Some(h) = self.peek() {
                                if h.is_ascii_hexdigit() {
                                    hex_str.push(h);
                                    self.bump();
                                } else {
                                    break;
                                }
                            }
                        }
                        if hex_str.len() == 4 {
                            if let Ok(code) = u32::from_str_radix(&hex_str, 16) {
                                if let Some(ch) = char::from_u32(code) {
                                    out.push(ch);
                                } else {
                                    out.push('\u{FFFD}');
                                }
                            }
                        } else {
                            out.push_str("\\u");
                            out.push_str(&hex_str);
                        }
                    }
                    Some('x') => {
                        let mut hex_str = String::new();
                        for _ in 0..2 {
                            if let Some(h) = self.peek() {
                                if h.is_ascii_hexdigit() {
                                    hex_str.push(h);
                                    self.bump();
                                } else {
                                    break;
                                }
                            }
                        }
                        if let Ok(code) = u32::from_str_radix(&hex_str, 16) {
                            self.fixes.push("converted_hex_escape");
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                    }
                    Some(other) => {
                        self.fixes.push("fixed_invalid_escape");
                        out.push(other);
                    }
                    None => {
                        self.fixes.push("closed_truncated_string");
                        break;
                    }
                }
            } else if c == '\n' || c == '\r' || c == '\t' {
                self.fixes.push("escaped_control_char");
                out.push(c);
            } else {
                out.push(c);
            }
        }
        self.fixes.push("closed_truncated_string");
        Ok(out)
    }

    fn parse_unquoted_key(&mut self) -> String {
        let mut key = String::new();
        while let Some(c) = self.peek() {
            if c == ':' || c == '=' || c == '}' || c == ',' || c.is_whitespace() {
                break;
            }
            key.push(c);
            self.bump();
        }
        key
    }

    fn parse_number(&mut self) -> ToolResult<Value> {
        let start = self.pos;
        if self.peek() == Some('+') {
            self.fixes.push("stripped_leading_plus");
            self.bump();
        }
        let mut raw = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-' | '_') {
                raw.push(c);
                self.bump();
            } else {
                break;
            }
        }
        let clean = raw.replace('_', "");
        if raw.contains('_') {
            self.fixes.push("stripped_numeric_underscores");
        }
        // Hex literal (JSON5)
        if let Some(hex_body) = clean
            .strip_prefix("0x")
            .or_else(|| clean.strip_prefix("0X"))
        {
            if let Ok(v) = i64::from_str_radix(hex_body, 16) {
                self.fixes.push("converted_hex_number");
                return Ok(Value::Number(v.into()));
            }
        }
        let normalized = if clean.starts_with('.') {
            self.fixes.push("added_leading_zero");
            format!("0{clean}")
        } else if clean.starts_with("-.") {
            self.fixes.push("added_leading_zero");
            format!("-0{}", &clean[1..])
        } else if clean.ends_with('.') {
            self.fixes.push("added_trailing_zero");
            format!("{clean}0")
        } else {
            clean
        };

        if let Ok(i) = normalized.parse::<i64>() {
            return Ok(Value::Number(i.into()));
        }
        if let Ok(u) = normalized.parse::<u64>() {
            return Ok(Value::Number(u.into()));
        }
        if let Ok(f) = normalized.parse::<f64>() {
            if let Some(n) = serde_json::Number::from_f64(f) {
                return Ok(Value::Number(n));
            }
        }
        // Fallback: treat as string if not a valid number
        self.pos = start;
        self.parse_word_or_bare_string()
    }

    fn parse_word_or_bare_string(&mut self) -> ToolResult<Value> {
        let mut word = String::new();
        while let Some(c) = self.peek() {
            if matches!(c, ',' | '}' | ']' | ':' | '\n' | '\r') {
                break;
            }
            word.push(c);
            self.bump();
        }
        let trimmed = word.trim();
        match trimmed {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            "null" => Ok(Value::Null),
            "True" | "TRUE" => {
                self.fixes.push("normalized_python_bool");
                Ok(Value::Bool(true))
            }
            "False" | "FALSE" => {
                self.fixes.push("normalized_python_bool");
                Ok(Value::Bool(false))
            }
            "None" | "NONE" | "undefined" | "NaN" | "Infinity" | "-Infinity" => {
                self.fixes.push("normalized_null_literal");
                Ok(Value::Null)
            }
            _ => {
                self.fixes.push("quoted_bare_string");
                Ok(Value::String(trimmed.to_owned()))
            }
        }
    }
}
