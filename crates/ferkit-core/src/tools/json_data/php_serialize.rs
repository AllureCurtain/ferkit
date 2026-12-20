//! PHP `serialize()` & PHP array literal <-> JSON converter (`php-serialize`).

use serde_json::{Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Converts PHP `serialize()` payloads and PHP array syntax (`['k' => 'v']` / `array(...)`) to and from JSON.
pub struct PhpSerializeTool;

impl Tool for PhpSerializeTool {
    fn id(&self) -> &'static str {
        "php-serialize"
    }

    fn name(&self) -> &'static str {
        "PHP Serialize & Array <-> JSON"
    }

    fn summary(&self) -> &'static str {
        "Convert PHP serialize() strings and PHP array literals to/from formatted JSON offline"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["php-unserialize", "php-array"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "php",
            "serialize",
            "unserialize",
            "array",
            "json",
            "laravel",
            "wordpress",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        if (s.starts_with("a:") || s.starts_with("O:") || s.starts_with("s:"))
            && (s.contains(":{") || s.ends_with(';'))
            && s.len() >= 6
        {
            return Confidence::new(0.88);
        }
        if (s.starts_with("array(") || (s.starts_with('[') && s.contains("=>"))) && s.contains("=>")
        {
            return Confidence::new(0.84);
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "mode",
            "Conversion Mode",
            "Auto-detect PHP serialize/array vs JSON, or pick a specific conversion direction",
            vec![
                "auto",
                "unserialize-to-json",
                "json-to-serialize",
                "php-array-to-json",
                "json-to-php-array",
            ],
            "auto",
        )]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        match options.get_str("mode", "auto") {
            "json-to-serialize" | "json-to-php-array" => (Some("json"), None),
            _ => (None, Some("json")),
        }
    }

    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match options.get_str("mode", "auto") {
            "json-to-php-array" => "php",
            "json-to-serialize" => "txt",
            _ => "json",
        }
    }

    fn invert_options(&self, options: &mut ToolOptions) -> bool {
        let next = match options.get_str("mode", "auto") {
            "unserialize-to-json" => Some("json-to-serialize"),
            "json-to-serialize" => Some("unserialize-to-json"),
            "php-array-to-json" => Some("json-to-php-array"),
            "json-to-php-array" => Some("php-array-to-json"),
            _ => None,
        };
        if let Some(m) = next {
            options.insert("mode", crate::OptionValue::Text(m.to_owned()));
            true
        } else {
            false
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            r#"a:3:{s:4:"user";s:3:"yao";s:5:"roles";a:2:{i:0;s:5:"admin";i:1;s:3:"dev";}s:6:"active";b:1;}"#,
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
        let s = raw.trim();
        if s.is_empty() {
            return Err(ToolError::InvalidInput("input is empty".to_owned()));
        }

        let mode = options.get_str("mode", "auto");
        let effective = if mode == "auto" {
            if is_php_serialized(s) {
                "unserialize-to-json"
            } else if s.starts_with("array(") || s.contains("=>") {
                "php-array-to-json"
            } else {
                "json-to-serialize"
            }
        } else {
            mode
        };

        match effective {
            "unserialize-to-json" => {
                let mut parser = PhpSerParser::new(s.as_bytes(), cancel);
                let val = parser.parse_value(0)?;
                let text = serde_json::to_string_pretty(&val)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, val))
            }
            "json-to-serialize" => {
                let val: Value = serde_json::from_str(s)
                    .map_err(|e| ToolError::InvalidInput(format!("invalid JSON: {e}")))?;
                let mut out = String::new();
                php_serialize_value(&val, &mut out);
                Ok(ToolOutput::text(out))
            }
            "php-array-to-json" => {
                let mut parser = PhpArrayParser::new(s, cancel);
                let val = parser.parse_value(0)?;
                let text = serde_json::to_string_pretty(&val)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, val))
            }
            "json-to-php-array" => {
                let val: Value = serde_json::from_str(s)
                    .map_err(|e| ToolError::InvalidInput(format!("invalid JSON: {e}")))?;
                let out = value_to_php_array(&val, 0);
                Ok(ToolOutput::text(out))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn is_php_serialized(s: &str) -> bool {
    s == "N;"
        || s.starts_with("b:")
        || s.starts_with("i:")
        || s.starts_with("d:")
        || s.starts_with("s:")
        || s.starts_with("a:")
        || s.starts_with("O:")
}

fn php_serialize_value(val: &Value, out: &mut String) {
    match val {
        Value::Null => out.push_str("N;"),
        Value::Bool(b) => out.push_str(if *b { "b:1;" } else { "b:0;" }),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                out.push_str(&format!("i:{i};"));
            } else if let Some(u) = n.as_u64() {
                out.push_str(&format!("i:{u};"));
            } else if let Some(f) = n.as_f64() {
                out.push_str(&format!("d:{f};"));
            }
        }
        Value::String(s) => {
            out.push_str(&format!("s:{}:\"{s}\";", s.len()));
        }
        Value::Array(arr) => {
            out.push_str(&format!("a:{}:{{", arr.len()));
            for (idx, item) in arr.iter().enumerate() {
                out.push_str(&format!("i:{idx};"));
                php_serialize_value(item, out);
            }
            out.push('}');
        }
        Value::Object(map) => {
            out.push_str(&format!("a:{}:{{", map.len()));
            for (k, v) in map {
                out.push_str(&format!("s:{}:\"{k}\";", k.len()));
                php_serialize_value(v, out);
            }
            out.push('}');
        }
    }
}

fn value_to_php_array(val: &Value, indent: usize) -> String {
    let pad = "    ".repeat(indent);
    let inner_pad = "    ".repeat(indent + 1);
    match val {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => if *b { "true" } else { "false" }.to_owned(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'")),
        Value::Array(arr) => {
            if arr.is_empty() {
                return "[]".to_owned();
            }
            let items: Vec<String> = arr
                .iter()
                .map(|v| format!("{inner_pad}{},", value_to_php_array(v, indent + 1)))
                .collect();
            format!("[\n{}\n{pad}]", items.join("\n"))
        }
        Value::Object(map) => {
            if map.is_empty() {
                return "[]".to_owned();
            }
            let items: Vec<String> = map
                .iter()
                .map(|(k, v)| {
                    let ek = k.replace('\\', "\\\\").replace('\'', "\\'");
                    format!(
                        "{inner_pad}'{ek}' => {},",
                        value_to_php_array(v, indent + 1)
                    )
                })
                .collect();
            format!("[\n{}\n{pad}]", items.join("\n"))
        }
    }
}

struct PhpSerParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    cancel: &'a CancellationToken,
}

impl<'a> PhpSerParser<'a> {
    fn new(bytes: &'a [u8], cancel: &'a CancellationToken) -> Self {
        Self {
            bytes,
            pos: 0,
            cancel,
        }
    }

    fn expect_byte(&mut self, expected: u8) -> ToolResult<()> {
        match self.bytes.get(self.pos).copied() {
            Some(b) if b == expected => {
                self.pos += 1;
                Ok(())
            }
            other => Err(ToolError::InvalidInput(format!(
                "PHP serialize syntax error at byte {}: expected `{}`, found `{:?}`",
                self.pos,
                expected as char,
                other.map(|c| c as char)
            ))),
        }
    }

    fn read_until(&mut self, delim: u8) -> ToolResult<String> {
        let start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos] != delim {
            self.pos += 1;
        }
        if self.pos >= self.bytes.len() {
            return Err(ToolError::InvalidInput(format!(
                "unexpected end of PHP serialized stream waiting for `{}`",
                delim as char
            )));
        }
        let s = String::from_utf8_lossy(&self.bytes[start..self.pos]).into_owned();
        self.pos += 1;
        Ok(s)
    }

    fn read_sized_string(&mut self) -> ToolResult<String> {
        let len_str = self.read_until(b':')?;
        let len: usize = len_str.parse().map_err(|_| {
            ToolError::InvalidInput(format!("invalid PHP string length `{len_str}`"))
        })?;
        self.expect_byte(b'"')?;
        if self.pos + len > self.bytes.len() {
            return Err(ToolError::InvalidInput(
                "PHP serialized string length exceeds input".into(),
            ));
        }
        let s = String::from_utf8_lossy(&self.bytes[self.pos..self.pos + len]).into_owned();
        self.pos += len;
        self.expect_byte(b'"')?;
        Ok(s)
    }

    fn parse_value(&mut self, depth: usize) -> ToolResult<Value> {
        self.cancel.check()?;
        if depth > 128 {
            return Err(ToolError::InvalidInput(
                "PHP nesting depth exceeded 128".into(),
            ));
        }
        let tag = self.bytes.get(self.pos).copied().ok_or_else(|| {
            ToolError::InvalidInput("unexpected EOF in PHP serialized data".into())
        })?;
        self.pos += 1;
        match tag {
            b'N' => {
                self.expect_byte(b';')?;
                Ok(Value::Null)
            }
            b'b' => {
                self.expect_byte(b':')?;
                let v = self.read_until(b';')?;
                Ok(Value::Bool(v == "1"))
            }
            b'i' => {
                self.expect_byte(b':')?;
                let v = self.read_until(b';')?;
                let n: i64 = v
                    .parse()
                    .map_err(|_| ToolError::InvalidInput(format!("invalid PHP int `{v}`")))?;
                Ok(Value::Number(n.into()))
            }
            b'd' => {
                self.expect_byte(b':')?;
                let v = self.read_until(b';')?;
                let f: f64 = v
                    .parse()
                    .map_err(|_| ToolError::InvalidInput(format!("invalid PHP float `{v}`")))?;
                Ok(serde_json::Number::from_f64(f)
                    .map(Value::Number)
                    .unwrap_or(Value::Null))
            }
            b's' => {
                self.expect_byte(b':')?;
                let s = self.read_sized_string()?;
                self.expect_byte(b';')?;
                Ok(Value::String(s))
            }
            b'a' => {
                self.expect_byte(b':')?;
                let count_str = self.read_until(b':')?;
                let count: usize = count_str.parse().map_err(|_| {
                    ToolError::InvalidInput(format!("invalid PHP array size `{count_str}`"))
                })?;
                self.expect_byte(b'{')?;
                let mut pairs = Vec::with_capacity(count.min(1024));
                let mut is_list = true;
                for idx in 0..count {
                    let k = self.parse_value(depth + 1)?;
                    let v = self.parse_value(depth + 1)?;
                    if k.as_u64() != Some(idx as u64) {
                        is_list = false;
                    }
                    pairs.push((k, v));
                }
                self.expect_byte(b'}')?;
                if is_list {
                    Ok(Value::Array(pairs.into_iter().map(|(_, v)| v).collect()))
                } else {
                    let mut map = Map::new();
                    for (k, v) in pairs {
                        let key = match k {
                            Value::String(s) => s,
                            other => other.to_string(),
                        };
                        map.insert(key, v);
                    }
                    Ok(Value::Object(map))
                }
            }
            b'O' => {
                self.expect_byte(b':')?;
                let class_name = self.read_sized_string()?;
                self.expect_byte(b':')?;
                let count_str = self.read_until(b':')?;
                let count: usize = count_str.parse().map_err(|_| {
                    ToolError::InvalidInput(format!("invalid PHP object prop count `{count_str}`"))
                })?;
                self.expect_byte(b'{')?;
                let mut map = Map::new();
                map.insert("__class".to_owned(), Value::String(class_name));
                for _ in 0..count {
                    let k = self.parse_value(depth + 1)?;
                    let v = self.parse_value(depth + 1)?;
                    let raw_key = match k {
                        Value::String(s) => {
                            // Strip PHP private/protected `\0Class\0prop` visibility prefix cleanly
                            s.rsplit('\0').next().unwrap_or(&s).to_owned()
                        }
                        other => other.to_string(),
                    };
                    map.insert(raw_key, v);
                }
                self.expect_byte(b'}')?;
                Ok(Value::Object(map))
            }
            other => Err(ToolError::InvalidInput(format!(
                "unsupported PHP serialize type tag `{}` at byte {}",
                other as char,
                self.pos - 1
            ))),
        }
    }
}

struct PhpArrayParser<'a> {
    chars: Vec<char>,
    pos: usize,
    cancel: &'a CancellationToken,
}

impl<'a> PhpArrayParser<'a> {
    fn new(src: &str, cancel: &'a CancellationToken) -> Self {
        Self {
            chars: src.chars().collect(),
            pos: 0,
            cancel,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.chars.get(self.pos).copied()?;
        self.pos += 1;
        Some(c)
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c.is_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn starts_with_ci(&self, kw: &str) -> bool {
        let target: Vec<char> = kw.chars().collect();
        if self.pos + target.len() > self.chars.len() {
            return false;
        }
        for (i, tc) in target.iter().enumerate() {
            if !self.chars[self.pos + i].eq_ignore_ascii_case(tc) {
                return false;
            }
        }
        true
    }

    fn parse_value(&mut self, depth: usize) -> ToolResult<Value> {
        self.cancel.check()?;
        if depth > 128 {
            return Err(ToolError::InvalidInput(
                "PHP array nesting exceeded 128".into(),
            ));
        }
        self.skip_ws();
        // Skip optional `<?php` or `return` prefix
        if self.starts_with_ci("<?php") {
            self.pos += 5;
            self.skip_ws();
        }
        if self.starts_with_ci("return")
            && self
                .chars
                .get(self.pos + 6)
                .is_some_and(|c| c.is_whitespace())
        {
            self.pos += 6;
            self.skip_ws();
        }
        match self.peek() {
            Some('[') => {
                self.bump();
                self.parse_array_body(']', depth + 1)
            }
            Some('a') | Some('A') if self.starts_with_ci("array") => {
                self.pos += 5;
                self.skip_ws();
                if self.bump() != Some('(') {
                    return Err(ToolError::InvalidInput("expected `(` after `array`".into()));
                }
                self.parse_array_body(')', depth + 1)
            }
            Some('\'') => Ok(Value::String(self.parse_quoted('\'')?)),
            Some('"') => Ok(Value::String(self.parse_quoted('"')?)),
            Some(c) if c == '-' || c.is_ascii_digit() => self.parse_number(),
            Some(_) => self.parse_keyword(),
            None => Err(ToolError::InvalidInput(
                "unexpected end of PHP array".into(),
            )),
        }
    }

    fn parse_array_body(&mut self, close: char, depth: usize) -> ToolResult<Value> {
        let mut entries: Vec<(Option<String>, Value)> = Vec::new();
        let mut has_keys = false;
        loop {
            self.cancel.check()?;
            self.skip_ws();
            if self.peek() == Some(close) {
                self.bump();
                break;
            }
            if self.peek().is_none() {
                return Err(ToolError::InvalidInput(format!(
                    "unclosed PHP array, expected `{close}`"
                )));
            }
            let first = self.parse_value(depth)?;
            self.skip_ws();
            if self.peek() == Some('=') && self.chars.get(self.pos + 1) == Some(&'>') {
                self.pos += 2;
                has_keys = true;
                let val = self.parse_value(depth)?;
                let key = match first {
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                entries.push((Some(key), val));
            } else {
                entries.push((None, first));
            }
            self.skip_ws();
            if self.peek() == Some(',') {
                self.bump();
            } else if self.peek() == Some(close) {
                self.bump();
                break;
            } else {
                return Err(ToolError::InvalidInput(format!(
                    "expected `,` or `{close}` in PHP array"
                )));
            }
        }
        if has_keys {
            let mut map = Map::new();
            let mut auto_idx = 0usize;
            for (k, v) in entries {
                let key = k.unwrap_or_else(|| {
                    let s = auto_idx.to_string();
                    auto_idx += 1;
                    s
                });
                map.insert(key, v);
            }
            Ok(Value::Object(map))
        } else {
            Ok(Value::Array(entries.into_iter().map(|(_, v)| v).collect()))
        }
    }

    fn parse_quoted(&mut self, quote: char) -> ToolResult<String> {
        self.bump();
        let mut out = String::new();
        while let Some(c) = self.bump() {
            if c == quote {
                return Ok(out);
            }
            if c == '\\' {
                match self.bump() {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some(other) => out.push(other),
                    None => break,
                }
            } else {
                out.push(c);
            }
        }
        Err(ToolError::InvalidInput(
            "unterminated PHP string literal".into(),
        ))
    }

    fn parse_number(&mut self) -> ToolResult<Value> {
        let mut buf = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || matches!(c, '-' | '.' | 'e' | 'E' | '+') {
                buf.push(c);
                self.bump();
            } else {
                break;
            }
        }
        if let Ok(i) = buf.parse::<i64>() {
            Ok(Value::Number(i.into()))
        } else if let Ok(f) = buf.parse::<f64>() {
            Ok(serde_json::Number::from_f64(f)
                .map(Value::Number)
                .unwrap_or(Value::Null))
        } else {
            Err(ToolError::InvalidInput(format!(
                "invalid PHP number `{buf}`"
            )))
        }
    }

    fn parse_keyword(&mut self) -> ToolResult<Value> {
        let mut buf = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || c == '_' {
                buf.push(c);
                self.bump();
            } else {
                break;
            }
        }
        match buf.to_ascii_lowercase().as_str() {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            "null" => Ok(Value::Null),
            _ => Ok(Value::String(buf)),
        }
    }
}
