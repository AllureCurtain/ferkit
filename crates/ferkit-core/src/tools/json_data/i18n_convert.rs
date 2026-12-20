//! Mobile & Web i18n resource converter (`i18n-convert`).
//! Converts between Android `strings.xml`, Apple `Localizable.strings`, GNU Gettext `.po`, and JSON.

use quick_xml::events::Event;
use quick_xml::Reader;
use serde_json::{Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Converts localization catalogs across Android `strings.xml`, iOS/macOS `Localizable.strings`,
/// GNU Gettext `.po`, and JSON key-value maps.
pub struct I18nConvertTool;

impl Tool for I18nConvertTool {
    fn id(&self) -> &'static str {
        "i18n-convert"
    }

    fn name(&self) -> &'static str {
        "Mobile & Web i18n Converter"
    }

    fn summary(&self) -> &'static str {
        "Convert Android strings.xml, iOS Localizable.strings, Gettext .po, and JSON localization catalogs"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["strings-xml", "localizable", "po-convert"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "i18n",
            "l10n",
            "android",
            "ios",
            "strings.xml",
            "localizable.strings",
            "gettext",
            "po",
            "json",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        if s.contains("<resources>") && s.contains("<string ") {
            return Confidence::new(0.92);
        }
        if s.contains("msgid ") && s.contains("msgstr ") {
            return Confidence::new(0.90);
        }
        let quoted_assigns = s
            .lines()
            .filter(|l| {
                let t = l.trim();
                t.starts_with('"') && t.contains("\" = \"") && t.ends_with("\";")
            })
            .count();
        if quoted_assigns >= 2 {
            return Confidence::new(0.88);
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "from",
                "Source Format",
                "Input localization file format (`auto` detects XML, .strings, .po, or JSON)",
                vec!["auto", "android-xml", "ios-strings", "po", "json"],
                "auto",
            ),
            OptionSpec::select_opt(
                "to",
                "Target Format",
                "Output localization file format",
                vec!["json", "android-xml", "ios-strings", "po"],
                "ios-strings",
            ),
        ]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        let in_lang = match options.get_str("from", "auto") {
            "android-xml" => Some("html"),
            "json" => Some("json"),
            _ => None,
        };
        let out_lang = match options.get_str("to", "ios-strings") {
            "android-xml" => Some("html"),
            "json" => Some("json"),
            _ => None,
        };
        (in_lang, out_lang)
    }

    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match options.get_str("to", "ios-strings") {
            "android-xml" => "xml",
            "ios-strings" => "strings",
            "po" => "po",
            "json" => "json",
            _ => "txt",
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<resources>\n  <string name=\"app_name\">FerKit</string>\n  <string name=\"welcome\">Welcome back, %1$s!</string>\n  <string name=\"save_btn\">Save Changes</string>\n</resources>"))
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

        let from = options.get_str("from", "auto");
        let to = options.get_str("to", "ios-strings");

        let source_fmt = if from == "auto" {
            detect_i18n_format(s)
        } else {
            from
        };

        let entries = match source_fmt {
            "android-xml" => parse_android_xml(s)?,
            "ios-strings" => parse_ios_strings(s)?,
            "po" => parse_po(s)?,
            "json" => parse_json_catalog(s)?,
            other => {
                return Err(ToolError::InvalidOption {
                    key: "from".to_owned(),
                    reason: format!("unsupported source format `{other}`"),
                })
            }
        };

        if entries.is_empty() {
            return Err(ToolError::InvalidInput(
                "no localization string entries found in input".into(),
            ));
        }

        let mut map = Map::new();
        for (k, v) in &entries {
            map.insert(k.clone(), Value::String(v.clone()));
        }

        let output_text = match to {
            "json" => serde_json::to_string_pretty(&Value::Object(map.clone()))
                .map_err(|e| ToolError::Execution(e.to_string()))?,
            "android-xml" => render_android_xml(&entries),
            "ios-strings" => render_ios_strings(&entries),
            "po" => render_po(&entries),
            other => {
                return Err(ToolError::InvalidOption {
                    key: "to".to_owned(),
                    reason: format!("unsupported target format `{other}`"),
                })
            }
        };

        Ok(ToolOutput::with_structured(output_text, Value::Object(map)))
    }
}

fn detect_i18n_format(s: &str) -> &'static str {
    if s.contains("<resources") || s.contains("<string ") {
        "android-xml"
    } else if s.contains("msgid ") && s.contains("msgstr ") {
        "po"
    } else if s.starts_with('{') {
        "json"
    } else {
        "ios-strings"
    }
}

fn parse_android_xml(xml: &str) -> ToolResult<Vec<(String, String)>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut entries = Vec::new();
    let mut current_name: Option<String> = None;
    let mut current_val = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.name().as_ref() == b"string" => {
                current_name = e
                    .attributes()
                    .flatten()
                    .find(|a| a.key.as_ref() == b"name")
                    .map(|a| String::from_utf8_lossy(&a.value).into_owned());
                current_val.clear();
            }
            Ok(Event::Text(e)) if current_name.is_some() => {
                let txt = String::from_utf8_lossy(e.as_ref());
                current_val.push_str(&unescape_xml(&txt));
            }
            Ok(Event::CData(e)) if current_name.is_some() => {
                current_val.push_str(&String::from_utf8_lossy(e.as_ref()));
            }
            Ok(Event::End(e)) if e.name().as_ref() == b"string" => {
                if let Some(name) = current_name.take() {
                    let unescaped = current_val
                        .replace("\\'", "'")
                        .replace("\\\"", "\"")
                        .replace("\\n", "\n");
                    entries.push((name, unescaped));
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(ToolError::InvalidInput(format!(
                    "Android strings.xml parse error: {e}"
                )))
            }
            _ => {}
        }
    }
    Ok(entries)
}

fn unescape_xml(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn parse_ios_strings(input: &str) -> ToolResult<Vec<(String, String)>> {
    let mut entries = Vec::new();
    let mut in_block_comment = false;
    for line in input.lines() {
        let mut s = line.trim();
        if in_block_comment {
            if let Some(end) = s.find("*/") {
                s = s[end + 2..].trim();
                in_block_comment = false;
            } else {
                continue;
            }
        }
        if s.starts_with("/*") {
            if let Some(end) = s.find("*/") {
                s = s[end + 2..].trim();
            } else {
                in_block_comment = true;
                continue;
            }
        }
        if s.is_empty() || s.starts_with("//") {
            continue;
        }
        if let Some((k, rest)) = parse_quoted_segment(s) {
            let rest = rest.trim_start();
            if let Some(after_eq) = rest.strip_prefix('=') {
                if let Some((v, _)) = parse_quoted_segment(after_eq.trim_start()) {
                    entries.push((k, v));
                }
            }
        }
    }
    Ok(entries)
}

fn parse_quoted_segment(s: &str) -> Option<(String, &str)> {
    let rest = s.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.char_indices();
    while let Some((idx, c)) = chars.next() {
        if c == '"' {
            return Some((out, &rest[idx + 1..]));
        }
        if c == '\\' {
            match chars.next().map(|(_, ch)| ch) {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => out.push(other),
                None => break,
            }
        } else {
            out.push(c);
        }
    }
    None
}

fn parse_po(input: &str) -> ToolResult<Vec<(String, String)>> {
    let mut entries = Vec::new();
    let mut cur_id: Option<String> = None;
    let mut cur_str: Option<String> = None;
    let mut active_field = 0u8; // 1 = msgid, 2 = msgstr

    let flush =
        |entries: &mut Vec<(String, String)>, id: &mut Option<String>, val: &mut Option<String>| {
            if let (Some(k), Some(v)) = (id.take(), val.take()) {
                if !k.is_empty() {
                    entries.push((k, v));
                }
            }
        };

    for line in input.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(rest) = t.strip_prefix("msgid ") {
            flush(&mut entries, &mut cur_id, &mut cur_str);
            if let Some((s, _)) = parse_quoted_segment(rest.trim()) {
                cur_id = Some(s);
                active_field = 1;
            }
        } else if let Some(rest) = t.strip_prefix("msgstr ") {
            if let Some((s, _)) = parse_quoted_segment(rest.trim()) {
                cur_str = Some(s);
                active_field = 2;
            }
        } else if t.starts_with('"') {
            if let Some((s, _)) = parse_quoted_segment(t) {
                if active_field == 1 {
                    if let Some(id) = cur_id.as_mut() {
                        id.push_str(&s);
                    }
                } else if active_field == 2 {
                    if let Some(val) = cur_str.as_mut() {
                        val.push_str(&s);
                    }
                }
            }
        }
    }
    flush(&mut entries, &mut cur_id, &mut cur_str);
    Ok(entries)
}

fn parse_json_catalog(input: &str) -> ToolResult<Vec<(String, String)>> {
    let val: Value = serde_json::from_str(input)
        .map_err(|e| ToolError::InvalidInput(format!("invalid JSON catalog: {e}")))?;
    let mut entries = Vec::new();
    flatten_json_strings(&val, "", &mut entries);
    Ok(entries)
}

fn flatten_json_strings(val: &Value, prefix: &str, out: &mut Vec<(String, String)>) {
    match val {
        Value::Object(map) => {
            for (k, v) in map {
                let next = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                flatten_json_strings(v, &next, out);
            }
        }
        Value::String(s) => out.push((prefix.to_owned(), s.clone())),
        Value::Number(n) => out.push((prefix.to_owned(), n.to_string())),
        Value::Bool(b) => out.push((prefix.to_owned(), b.to_string())),
        _ => {}
    }
}

fn render_android_xml(entries: &[(String, String)]) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<resources>\n");
    for (k, v) in entries {
        let key: String = k
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let val = v
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('\'', "\\'")
            .replace('"', "\\\"")
            .replace('\n', "\\n");
        out.push_str(&format!("    <string name=\"{key}\">{val}</string>\n"));
    }
    out.push_str("</resources>");
    out
}

fn escape_quoted(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}

fn render_ios_strings(entries: &[(String, String)]) -> String {
    entries
        .iter()
        .map(|(k, v)| format!("\"{}\" = \"{}\";", escape_quoted(k), escape_quoted(v)))
        .collect::<Vec<_>>()
        .join("\n")
}

fn render_po(entries: &[(String, String)]) -> String {
    entries
        .iter()
        .map(|(k, v)| {
            format!(
                "msgid \"{}\"\nmsgstr \"{}\"",
                escape_quoted(k),
                escape_quoted(v)
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}
