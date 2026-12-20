//! Bidirectional data format conversion across JSON, YAML, TOML, CSV, XML, Query String, INI, and Java `.properties`.

use std::collections::HashSet;
use std::fmt::Write as FmtWrite;

use quick_xml::events::Event;
use quick_xml::Reader;
use serde_json::{Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Converts structured data payloads seamlessly between JSON, YAML, TOML, CSV, XML, Query String, INI, and `.properties`.
pub struct DataConvertTool;

impl Tool for DataConvertTool {
    fn id(&self) -> &'static str {
        "data-convert"
    }

    fn name(&self) -> &'static str {
        "Data Format Converter"
    }

    fn summary(&self) -> &'static str {
        "Convert structured data between JSON, YAML, TOML, CSV, XML, Query String, INI, and `.properties`"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }

    fn aliases(&self) -> &'static [&'static str] {
        &[
            "convert",
            "yaml2json",
            "json2yaml",
            "toml2json",
            "xml2json",
            "json2xml",
            "ini2json",
            "properties",
        ]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "yaml",
            "toml",
            "csv",
            "json",
            "xml",
            "query",
            "form",
            "ini",
            "properties",
            "convert",
            "transform",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        if s.starts_with('{') || s.starts_with('[') || s.starts_with('<') {
            return Confidence::NONE; // Handled at higher priority by `json-format` / `xml-format`
        }
        if s.contains(" = ") && toml::from_str::<toml::Value>(s).is_ok() {
            return Confidence::new(0.78);
        }
        if (s.starts_with("---") || looks_like_yaml_mapping(s))
            && s.lines().count() >= 2
            && serde_yaml_ng::from_str::<Value>(s).is_ok_and(|v| v.is_object() || v.is_array())
        {
            return Confidence::new(0.76);
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "from",
                "Source Format",
                "Input format (`auto` detects JSON, XML, TOML, INI, Properties, Query, CSV, or YAML)",
                vec![
                    "auto",
                    "json",
                    "yaml",
                    "toml",
                    "csv",
                    "xml",
                    "query",
                    "ini",
                    "properties",
                ],
                "auto",
            ),
            OptionSpec::select_opt(
                "to",
                "Target Format",
                "Output data format",
                vec![
                    "json",
                    "yaml",
                    "toml",
                    "csv",
                    "xml",
                    "query",
                    "ini",
                    "properties",
                ],
                "json",
            ),
        ]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        let in_lang = match options.get_str("from", "auto") {
            "yaml" => Some("yaml"),
            "toml" => Some("toml"),
            "json" => Some("json"),
            "xml" => Some("html"),
            _ => None,
        };
        let out_lang = match options.get_str("to", "json") {
            "yaml" => Some("yaml"),
            "toml" => Some("toml"),
            "json" => Some("json"),
            "xml" => Some("html"),
            _ => None,
        };
        (in_lang, out_lang)
    }

    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match options.get_str("to", "json") {
            "csv" => "csv",
            "yaml" => "yaml",
            "toml" => "toml",
            "xml" => "xml",
            "json" => "json",
            "ini" => "ini",
            "properties" => "properties",
            _ => "txt",
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            r#"{"service":"ferkit","version":"0.1.0","offline":true}"#,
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
            return Err(ToolError::InvalidInput("empty input payload".to_owned()));
        }

        let from = options.get_str("from", "auto");
        let to = options.get_str("to", "json");

        let value = match from {
            "json" => parse_json(raw)?,
            "yaml" => parse_yaml(raw)?,
            "toml" => parse_toml(raw)?,
            "csv" => parse_csv(raw, cancel)?,
            "xml" => parse_xml(raw, cancel)?,
            "query" => parse_query_string(raw)?,
            "ini" => parse_ini(raw)?,
            "properties" => parse_properties(raw)?,
            "auto" => detect_and_parse(raw, cancel)?,
            other => {
                return Err(ToolError::InvalidOption {
                    key: "from".to_owned(),
                    reason: format!("unsupported source format `{other}`"),
                })
            }
        };

        cancel.check()?;
        let rendered = match to {
            "json" => serde_json::to_string_pretty(&value)
                .map_err(|e| ToolError::Execution(format!("JSON encode failed: {e}")))?,
            "yaml" => serde_yaml_ng::to_string(&value)
                .map_err(|e| ToolError::Execution(format!("YAML encode failed: {e}")))?,
            "toml" => {
                let toml_target = if value.is_object() {
                    value.clone()
                } else {
                    let mut wrapper = Map::new();
                    wrapper.insert("items".to_owned(), value.clone());
                    Value::Object(wrapper)
                };
                toml::to_string_pretty(&toml_target)
                    .map_err(|e| ToolError::Execution(format!("TOML encode failed: {e}")))?
            }
            "csv" => encode_csv(&value, cancel)?,
            "xml" => encode_xml(&value)?,
            "query" => encode_query_string(&value)?,
            "ini" => encode_ini(&value)?,
            "properties" => encode_properties(&value),
            other => {
                return Err(ToolError::InvalidOption {
                    key: "to".to_owned(),
                    reason: format!("unsupported target format `{other}`"),
                })
            }
        };

        Ok(ToolOutput::with_structured(
            rendered.trim_end().to_owned(),
            value,
        ))
    }
}

fn looks_like_yaml_mapping(s: &str) -> bool {
    let mut kv_lines = 0usize;
    for line in s.lines().take(20) {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with("- ") {
            continue;
        }
        if let Some((key, _)) = t.split_once(':') {
            let k = key.trim();
            if !k.is_empty()
                && !k.contains(char::is_whitespace)
                && k.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
            {
                kv_lines += 1;
            }
        }
    }
    kv_lines >= 2
}

fn parse_json(raw: &str) -> ToolResult<Value> {
    serde_json::from_str(raw).map_err(|e| ToolError::InvalidInput(format!("invalid JSON: {e}")))
}

fn parse_yaml(raw: &str) -> ToolResult<Value> {
    serde_yaml_ng::from_str(raw).map_err(|e| ToolError::InvalidInput(format!("invalid YAML: {e}")))
}

fn parse_toml(raw: &str) -> ToolResult<Value> {
    let tv: toml::Value =
        toml::from_str(raw).map_err(|e| ToolError::InvalidInput(format!("invalid TOML: {e}")))?;
    serde_json::to_value(tv).map_err(|e| ToolError::Execution(e.to_string()))
}

fn parse_csv(raw: &str, cancel: &CancellationToken) -> ToolResult<Value> {
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(raw.as_bytes());
    let headers = rdr
        .headers()
        .map_err(|e| ToolError::InvalidInput(format!("CSV header error: {e}")))?
        .clone();
    if headers.is_empty() {
        return Err(ToolError::InvalidInput("CSV has no headers".to_owned()));
    }
    let mut rows = Vec::new();
    for (idx, record) in rdr.records().enumerate() {
        if idx % 256 == 0 {
            cancel.check()?;
        }
        let rec = record.map_err(|e| ToolError::InvalidInput(format!("CSV row error: {e}")))?;
        let mut obj = Map::with_capacity(headers.len());
        for (h, field) in headers.iter().zip(rec.iter()) {
            obj.insert(h.to_owned(), infer_scalar(field));
        }
        rows.push(Value::Object(obj));
    }
    Ok(Value::Array(rows))
}

struct XmlFrame {
    name: String,
    attrs: Map<String, Value>,
    children: Map<String, Value>,
    text_buf: String,
}

fn parse_xml(raw: &str, cancel: &CancellationToken) -> ToolResult<Value> {
    let mut reader = Reader::from_str(raw.trim());
    reader.config_mut().trim_text(true);

    let mut stack: Vec<XmlFrame> = Vec::new();
    let mut root: Option<(String, Value)> = None;
    let mut events = 0usize;

    loop {
        if events.is_multiple_of(512) {
            cancel.check()?;
        }
        events += 1;

        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let mut attrs = Map::new();
                for attr in e.attributes() {
                    let attr = attr.map_err(|err| {
                        ToolError::InvalidInput(format!("XML attribute error: {err}"))
                    })?;
                    let key = format!("@{}", String::from_utf8_lossy(attr.key.as_ref()));
                    let val = attr
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .map_err(|err| {
                            ToolError::InvalidInput(format!("XML unescape error: {err}"))
                        })?
                        .into_owned();
                    attrs.insert(key, infer_scalar(&val));
                }
                stack.push(XmlFrame {
                    name,
                    attrs,
                    children: Map::new(),
                    text_buf: String::new(),
                });
            }
            Ok(Event::Empty(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let mut attrs = Map::new();
                for attr in e.attributes() {
                    let attr = attr.map_err(|err| {
                        ToolError::InvalidInput(format!("XML attribute error: {err}"))
                    })?;
                    let key = format!("@{}", String::from_utf8_lossy(attr.key.as_ref()));
                    let val = attr
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .map_err(|err| {
                            ToolError::InvalidInput(format!("XML unescape error: {err}"))
                        })?
                        .into_owned();
                    attrs.insert(key, infer_scalar(&val));
                }
                let node_val = if attrs.is_empty() {
                    Value::Null
                } else {
                    Value::Object(attrs)
                };
                if let Some(parent) = stack.last_mut() {
                    insert_xml_child(&mut parent.children, name, node_val);
                } else {
                    root = Some((name, node_val));
                }
            }
            Ok(Event::Text(e)) => {
                let txt = e.decode().map_err(|err| {
                    ToolError::InvalidInput(format!("XML text decode error: {err}"))
                })?;
                let unescaped = quick_xml::escape::unescape(&txt)
                    .map_err(|err| ToolError::InvalidInput(format!("XML entity error: {err}")))?;
                if !unescaped.is_empty() {
                    if let Some(top) = stack.last_mut() {
                        top.text_buf.push_str(&unescaped);
                    }
                }
            }
            Ok(Event::CData(e)) => {
                let txt = String::from_utf8_lossy(e.as_ref());
                if let Some(top) = stack.last_mut() {
                    top.text_buf.push_str(&txt);
                }
            }
            Ok(Event::End(e)) => {
                let end_name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let frame = stack.pop().ok_or_else(|| {
                    ToolError::InvalidInput(format!("unexpected closing XML tag `</{end_name}>`"))
                })?;
                if frame.name != end_name {
                    return Err(ToolError::InvalidInput(format!(
                        "mismatched XML closing tag: expected `</{}>`, got `</{end_name}>`",
                        frame.name
                    )));
                }
                let val = finalize_xml_frame(frame);
                if let Some(parent) = stack.last_mut() {
                    insert_xml_child(&mut parent.children, end_name, val);
                } else {
                    root = Some((end_name, val));
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(err) => {
                return Err(ToolError::InvalidInput(format!(
                    "invalid XML at byte {}: {err}",
                    reader.error_position()
                )));
            }
        }
    }

    if let Some(unclosed) = stack.last() {
        return Err(ToolError::InvalidInput(format!(
            "unclosed XML element `<{}>`",
            unclosed.name
        )));
    }

    let (root_name, root_val) =
        root.ok_or_else(|| ToolError::InvalidInput("XML contains no root element".to_owned()))?;
    let mut wrapper = Map::new();
    wrapper.insert(root_name, root_val);
    Ok(Value::Object(wrapper))
}

fn insert_xml_child(map: &mut Map<String, Value>, key: String, val: Value) {
    match map.get_mut(&key) {
        None => {
            map.insert(key, val);
        }
        Some(Value::Array(arr)) => {
            arr.push(val);
        }
        Some(prev) => {
            let old = prev.take();
            *prev = Value::Array(vec![old, val]);
        }
    }
}

fn finalize_xml_frame(frame: XmlFrame) -> Value {
    let trimmed_text = frame.text_buf.trim();
    if frame.attrs.is_empty() && frame.children.is_empty() {
        if trimmed_text.is_empty() {
            Value::String(String::new())
        } else {
            infer_scalar(trimmed_text)
        }
    } else {
        let mut obj = frame.attrs;
        for (k, v) in frame.children {
            obj.insert(k, v);
        }
        if !trimmed_text.is_empty() {
            obj.insert("#text".to_owned(), infer_scalar(trimmed_text));
        }
        Value::Object(obj)
    }
}

fn encode_xml(value: &Value) -> ToolResult<String> {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    match value {
        Value::Object(map) if map.len() == 1 => {
            if let Some((k, v)) = map.iter().next() {
                write_xml_node(&mut out, k, v, 0);
            }
        }
        other => {
            write_xml_node(&mut out, "root", other, 0);
        }
    }
    Ok(out)
}

fn sanitize_xml_tag(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for (idx, ch) in name.chars().enumerate() {
        let valid = if idx == 0 {
            ch.is_ascii_alphabetic() || ch == '_'
        } else {
            ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.')
        };
        if valid {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "item".to_owned()
    } else {
        out
    }
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

fn write_xml_node(out: &mut String, raw_tag: &str, value: &Value, depth: usize) {
    let tag = sanitize_xml_tag(raw_tag);
    let indent = "  ".repeat(depth);
    match value {
        Value::Null => {
            let _ = writeln!(out, "{indent}<{tag}/>");
        }
        Value::Bool(b) => {
            let _ = writeln!(out, "{indent}<{tag}>{b}</{tag}>");
        }
        Value::Number(n) => {
            let _ = writeln!(out, "{indent}<{tag}>{n}</{tag}>");
        }
        Value::String(s) => {
            let _ = writeln!(out, "{indent}<{tag}>{}</{tag}>", xml_escape(s));
        }
        Value::Array(items) => {
            if items.is_empty() {
                let _ = writeln!(out, "{indent}<{tag}/>");
            } else {
                for item in items {
                    write_xml_node(out, &tag, item, depth);
                }
            }
        }
        Value::Object(map) => {
            let mut attrs = String::new();
            let mut text_val: Option<String> = None;
            let mut children: Vec<(&String, &Value)> = Vec::new();
            for (k, v) in map {
                if let Some(attr_name) = k.strip_prefix('@') {
                    let val_s = scalar_to_string(v);
                    let _ = write!(
                        &mut attrs,
                        " {}=\"{}\"",
                        sanitize_xml_tag(attr_name),
                        xml_escape(&val_s)
                    );
                } else if k == "#text" {
                    text_val = Some(scalar_to_string(v));
                } else {
                    children.push((k, v));
                }
            }
            if children.is_empty() {
                if let Some(txt) = text_val {
                    let _ = writeln!(out, "{indent}<{tag}{attrs}>{}</{tag}>", xml_escape(&txt));
                } else {
                    let _ = writeln!(out, "{indent}<{tag}{attrs}/>");
                }
            } else {
                let _ = writeln!(out, "{indent}<{tag}{attrs}>");
                if let Some(txt) = text_val {
                    let _ = writeln!(out, "{}  {}", indent, xml_escape(&txt));
                }
                for (ck, cv) in children {
                    write_xml_node(out, ck, cv, depth + 1);
                }
                let _ = writeln!(out, "{indent}</{tag}>");
            }
        }
    }
}

fn parse_query_string(raw: &str) -> ToolResult<Value> {
    let trimmed = raw.trim();
    let qs = if let Some((_, after_q)) = trimmed.split_once('?') {
        after_q.split('#').next().unwrap_or(after_q)
    } else {
        trimmed.trim_start_matches('?')
    };
    if qs.is_empty() {
        return Ok(Value::Object(Map::new()));
    }
    let mut map = Map::new();
    for pair in qs.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k_raw, v_raw) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        let key = decode_form_component(k_raw);
        let val_str = decode_form_component(v_raw);
        let val = infer_scalar(&val_str);
        match map.get_mut(&key) {
            None => {
                map.insert(key, val);
            }
            Some(Value::Array(arr)) => {
                arr.push(val);
            }
            Some(prev) => {
                let old = prev.take();
                *prev = Value::Array(vec![old, val]);
            }
        }
    }
    Ok(Value::Object(map))
}

fn decode_form_component(raw: &str) -> String {
    let plus_as_space = raw.replace('+', " ");
    urlencoding::decode(&plus_as_space)
        .map(|c| c.into_owned())
        .unwrap_or(plus_as_space)
}

fn encode_query_string(value: &Value) -> ToolResult<String> {
    let obj = value.as_object().ok_or_else(|| {
        ToolError::InvalidInput("Query String output requires a JSON object".to_owned())
    })?;
    let mut pairs = Vec::new();
    flatten_query_pairs("", obj, &mut pairs);
    Ok(pairs.join("&"))
}

fn flatten_query_pairs(prefix: &str, map: &Map<String, Value>, out: &mut Vec<String>) {
    for (k, v) in map {
        let full_key = if prefix.is_empty() {
            k.clone()
        } else {
            format!("{prefix}.{k}")
        };
        match v {
            Value::Object(child) => flatten_query_pairs(&full_key, child, out),
            Value::Array(items) => {
                for item in items {
                    let val = scalar_to_string(item);
                    out.push(format!(
                        "{}={}",
                        urlencoding::encode(&full_key),
                        urlencoding::encode(&val)
                    ));
                }
            }
            Value::Null => {
                out.push(format!("{}=", urlencoding::encode(&full_key)));
            }
            other => {
                let val = scalar_to_string(other);
                out.push(format!(
                    "{}={}",
                    urlencoding::encode(&full_key),
                    urlencoding::encode(&val)
                ));
            }
        }
    }
}

fn parse_ini(raw: &str) -> ToolResult<Value> {
    let mut root = Map::new();
    let mut current_section: Option<String> = None;

    for (line_no, line) in raw.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with(';') || t.starts_with('#') {
            continue;
        }
        if t.starts_with('[') && t.ends_with(']') && t.len() >= 2 {
            let sec = t[1..t.len() - 1].trim().to_owned();
            if sec.is_empty() {
                return Err(ToolError::InvalidInput(format!(
                    "empty INI section name on line {}",
                    line_no + 1
                )));
            }
            root.entry(sec.clone())
                .or_insert_with(|| Value::Object(Map::new()));
            current_section = Some(sec);
            continue;
        }
        let Some((k_raw, v_raw)) = t.split_once('=') else {
            return Err(ToolError::InvalidInput(format!(
                "invalid INI line {} (expected `key = value` or `[section]`)",
                line_no + 1
            )));
        };
        let key = k_raw.trim().to_owned();
        let val_str = strip_matching_quotes(v_raw.trim());
        let val = infer_scalar(&val_str);
        if let Some(sec) = &current_section {
            if let Some(Value::Object(sec_map)) = root.get_mut(sec) {
                sec_map.insert(key, val);
            }
        } else {
            root.insert(key, val);
        }
    }
    Ok(Value::Object(root))
}

fn encode_ini(value: &Value) -> ToolResult<String> {
    let obj = value
        .as_object()
        .ok_or_else(|| ToolError::InvalidInput("INI output requires a JSON object".to_owned()))?;
    let mut out = String::new();
    let mut sections: Vec<(&String, &Map<String, Value>)> = Vec::new();
    for (k, v) in obj {
        if let Value::Object(sec) = v {
            sections.push((k, sec));
        } else {
            let _ = writeln!(out, "{k} = {}", format_ini_value(v));
        }
    }
    for (sec_name, sec_map) in sections {
        if !out.is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }
        let _ = writeln!(out, "[{sec_name}]");
        write_ini_section(&mut out, "", sec_map);
    }
    Ok(out)
}

fn write_ini_section(out: &mut String, prefix: &str, map: &Map<String, Value>) {
    for (k, v) in map {
        let full = if prefix.is_empty() {
            k.clone()
        } else {
            format!("{prefix}.{k}")
        };
        if let Value::Object(nested) = v {
            write_ini_section(out, &full, nested);
        } else {
            let _ = writeln!(out, "{full} = {}", format_ini_value(v));
        }
    }
}

fn format_ini_value(v: &Value) -> String {
    match v {
        Value::String(s) => {
            if s.contains(';') || s.contains('#') || s.starts_with(' ') || s.ends_with(' ') {
                format!("\"{}\"", s.replace('"', "\\\""))
            } else {
                s.clone()
            }
        }
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn parse_properties(raw: &str) -> ToolResult<Value> {
    let mut root = Map::new();
    let mut logical_lines: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut continuing = false;

    for raw_line in raw.lines() {
        let piece = if continuing {
            raw_line.trim_start()
        } else {
            raw_line.trim()
        };
        if !continuing && (piece.is_empty() || piece.starts_with('#') || piece.starts_with('!')) {
            continue;
        }
        let trailing_backslashes = piece.chars().rev().take_while(|&c| c == '\\').count();
        if trailing_backslashes % 2 == 1 {
            current.push_str(&piece[..piece.len() - 1]);
            continuing = true;
        } else {
            current.push_str(piece);
            logical_lines.push(std::mem::take(&mut current));
            continuing = false;
        }
    }
    if !current.is_empty() {
        logical_lines.push(current);
    }

    for line in logical_lines {
        let sep_idx = line.find(['=', ':']);
        let (k_raw, v_raw) = match sep_idx {
            Some(idx) => (&line[..idx], &line[idx + 1..]),
            None => match line.split_once(char::is_whitespace) {
                Some((k, v)) => (k, v),
                None => (line.as_str(), ""),
            },
        };
        let key = unescape_properties(k_raw.trim());
        let val_str = unescape_properties(v_raw.trim());
        if !key.is_empty() {
            insert_dotted_path(&mut root, &key, infer_scalar(&val_str));
        }
    }
    Ok(Value::Object(root))
}

fn insert_dotted_path(map: &mut Map<String, Value>, dotted: &str, val: Value) {
    let parts: Vec<&str> = dotted.split('.').collect();
    if parts.len() <= 1 {
        map.insert(dotted.to_owned(), val);
        return;
    }
    let Some((&leaf, parents)) = parts.split_last() else {
        return;
    };
    let mut cur = map;
    for part in parents {
        let entry = cur
            .entry((*part).to_owned())
            .or_insert_with(|| Value::Object(Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(Map::new());
        }
        let Some(obj) = entry.as_object_mut() else {
            return;
        };
        cur = obj;
    }
    cur.insert(leaf.to_owned(), val);
}

fn unescape_properties(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            match chars[i + 1] {
                'n' => {
                    out.push('\n');
                    i += 2;
                }
                'r' => {
                    out.push('\r');
                    i += 2;
                }
                't' => {
                    out.push('\t');
                    i += 2;
                }
                '\\' => {
                    out.push('\\');
                    i += 2;
                }
                'u' if i + 6 <= chars.len() => {
                    let hex_s: String = chars[i + 2..i + 6].iter().collect();
                    if let Ok(cp) = u32::from_str_radix(&hex_s, 16) {
                        if let Some(ch) = char::from_u32(cp) {
                            out.push(ch);
                            i += 6;
                            continue;
                        }
                    }
                    out.push('\\');
                    i += 1;
                }
                other => {
                    out.push(other);
                    i += 2;
                }
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn encode_properties(value: &Value) -> String {
    let mut out = String::new();
    flatten_properties("", value, &mut out);
    out
}

fn flatten_properties(prefix: &str, value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                let next = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                flatten_properties(&next, v, out);
            }
        }
        Value::Array(arr) => {
            for (idx, item) in arr.iter().enumerate() {
                let next = if prefix.is_empty() {
                    idx.to_string()
                } else {
                    format!("{prefix}[{idx}]")
                };
                flatten_properties(&next, item, out);
            }
        }
        other => {
            let key = if prefix.is_empty() { "value" } else { prefix };
            let raw_val = scalar_to_string(other)
                .replace('\\', "\\\\")
                .replace('\n', "\\n")
                .replace('\r', "\\r")
                .replace('\t', "\\t");
            let _ = writeln!(out, "{key}={raw_val}");
        }
    }
}

fn strip_matching_quotes(s: &str) -> String {
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        s[1..s.len() - 1].to_owned()
    } else {
        s.to_owned()
    }
}

fn scalar_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn infer_scalar(field: &str) -> Value {
    if let Ok(i) = field.parse::<i64>() {
        Value::Number(i.into())
    } else if let Ok(b) = field.parse::<bool>() {
        Value::Bool(b)
    } else if let Ok(f) = field.parse::<f64>() {
        serde_json::Number::from_f64(f)
            .map(Value::Number)
            .unwrap_or_else(|| Value::String(field.to_owned()))
    } else {
        Value::String(field.to_owned())
    }
}

fn detect_and_parse(raw: &str, cancel: &CancellationToken) -> ToolResult<Value> {
    let s = raw.trim();
    if s.starts_with('{') || s.starts_with('[') {
        if let Ok(v) = parse_json(s) {
            return Ok(v);
        }
    }
    if s.starts_with('<') && s.ends_with('>') {
        if let Ok(v) = parse_xml(s, cancel) {
            return Ok(v);
        }
    }
    if !s.contains('\n') && s.contains('=') && (s.contains('&') || s.starts_with('?')) {
        if let Ok(v) = parse_query_string(s) {
            return Ok(v);
        }
    }
    if s.contains(" = ") {
        if let Ok(v) = parse_toml(s) {
            return Ok(v);
        }
        if let Ok(v) = parse_ini(s) {
            return Ok(v);
        }
    }
    if s.lines()
        .any(|l| l.trim().starts_with('[') && l.trim().ends_with(']'))
    {
        if let Ok(v) = parse_ini(s) {
            return Ok(v);
        }
    }
    if s.lines().next().is_some_and(|l| l.contains(',')) && !s.contains(": ") {
        if let Ok(v) = parse_csv(s, cancel) {
            return Ok(v);
        }
    }
    if s.lines().any(|l| {
        let t = l.trim();
        !t.starts_with('#') && t.contains('.') && t.contains('=') && !t.contains(": ")
    }) {
        if let Ok(v) = parse_properties(s) {
            return Ok(v);
        }
    }
    parse_yaml(s)
}

fn encode_csv(value: &Value, cancel: &CancellationToken) -> ToolResult<String> {
    let arr = value.as_array().ok_or_else(|| {
        ToolError::InvalidInput("CSV output requires an array of JSON objects".to_owned())
    })?;
    if arr.is_empty() {
        return Ok(String::new());
    }

    // Collect the ordered union of keys across ALL rows so sparse/optional columns are preserved.
    let mut headers: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for (idx, item) in arr.iter().enumerate() {
        if idx % 256 == 0 {
            cancel.check()?;
        }
        let obj = item.as_object().ok_or_else(|| {
            ToolError::InvalidInput("CSV output requires array elements to be objects".to_owned())
        })?;
        for k in obj.keys() {
            if seen.insert(k.clone()) {
                headers.push(k.clone());
            }
        }
    }

    let mut wtr = csv::Writer::from_writer(Vec::new());
    wtr.write_record(&headers)
        .map_err(|e| ToolError::Execution(format!("CSV write error: {e}")))?;

    for (idx, item) in arr.iter().enumerate() {
        if idx % 256 == 0 {
            cancel.check()?;
        }
        let obj = item.as_object().expect("validated object row");
        let row: Vec<String> = headers
            .iter()
            .map(|h| match obj.get(h) {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Null) | None => String::new(),
                Some(other) => other.to_string(),
            })
            .collect();
        wtr.write_record(&row)
            .map_err(|e| ToolError::Execution(format!("CSV write error: {e}")))?;
    }

    let bytes = wtr
        .into_inner()
        .map_err(|e| ToolError::Execution(format!("CSV flush error: {e}")))?;
    String::from_utf8(bytes).map_err(|e| ToolError::Execution(e.to_string()))
}
