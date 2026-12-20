//! SQL Formatter (`sql-format`) and standards-compliant XML / SVG Formatter (`xml-format`).

use std::io::Cursor;

use quick_xml::events::Event;
use quick_xml::reader::Reader;
use quick_xml::writer::Writer;
use sqlformat::{Dialect, FormatOptions, Indent, QueryParams};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Formats SQL queries with configurable dialect, indentation, and keyword casing.
pub struct SqlFormatTool;

impl Tool for SqlFormatTool {
    fn id(&self) -> &'static str {
        "sql-format"
    }

    fn name(&self) -> &'static str {
        "SQL Formatter"
    }

    fn summary(&self) -> &'static str {
        "Format and indent SQL queries (Generic, PostgreSQL, SQL Server) with uppercase keywords"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["sql"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["sql", "postgres", "mysql", "sqlite", "query", "format"]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let up = sample.trim_start().to_ascii_uppercase();
        if (up.starts_with("SELECT ") && up.contains(" FROM "))
            || up.starts_with("INSERT INTO ")
            || up.starts_with("CREATE TABLE ")
            || (up.starts_with("UPDATE ") && up.contains(" SET "))
        {
            Confidence::new(0.87)
        } else {
            Confidence::NONE
        }
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "dialect",
                "Dialect",
                "SQL dialect parser rules",
                vec!["generic", "postgresql", "sqlserver"],
                "postgresql",
            ),
            OptionSpec::int_opt(
                "indent",
                "Indent Spaces",
                "Spaces per indentation level",
                2,
                Some(1),
                Some(8),
            ),
            OptionSpec::bool_opt(
                "uppercase",
                "Uppercase Keywords",
                "Convert SQL reserved keywords to UPPERCASE",
                true,
            ),
        ]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (Some("sql"), Some("sql"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("select u.id, u.email, count(o.id) as total_orders from users u left join orders o on o.user_id = u.id where u.active = true group by u.id order by total_orders desc limit 20;"))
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
            return Err(ToolError::InvalidInput("empty SQL input".to_owned()));
        }

        let dialect = match options.get_str("dialect", "postgresql") {
            "sqlserver" => Dialect::SQLServer,
            "generic" => Dialect::Generic,
            _ => Dialect::PostgreSql,
        };
        let spaces = options.get_i64("indent", 2).clamp(1, 8) as u8;
        let uppercase = options.get_bool("uppercase", true);

        let fmt_opts = FormatOptions {
            indent: Indent::Spaces(spaces),
            uppercase: Some(uppercase),
            lines_between_queries: 2,
            dialect,
            ..FormatOptions::default()
        };
        let formatted = sqlformat::format(raw.as_ref(), &QueryParams::None, &fmt_opts);
        Ok(ToolOutput::text(formatted))
    }
}

/// Validates, indents, or minifies XML / SVG / XHTML payloads using `quick-xml`.
pub struct XmlFormatTool;

impl Tool for XmlFormatTool {
    fn id(&self) -> &'static str {
        "xml-format"
    }

    fn name(&self) -> &'static str {
        "XML / SVG Formatter"
    }

    fn summary(&self) -> &'static str {
        "Validate, pretty-print, or minify XML, SVG, and plist documents"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["xml"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["xml", "svg", "xhtml", "plist", "format", "minify"]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        if s.starts_with("<?xml") {
            return Confidence::new(0.88);
        }
        if s.starts_with('<') && s.ends_with('>') && s.contains("</") {
            let lower = s.to_ascii_lowercase();
            // Do not hijack HTML5 documents or HTML fragments (which contain unclosed void tags
            // such as `<br>`, `<img>`, `<meta>`, `<input>` that strict XML parsers reject).
            const HTML_MARKERS: &[&str] = &[
                "<!doctype html",
                "<html",
                "<head>",
                "<head ",
                "<body>",
                "<body ",
                "<div",
                "<p>",
                "<p ",
                "<span",
                "<h1",
                "<h2",
                "<h3",
                "<br",
                "<img ",
                "<meta ",
                "<script",
                "<style",
                "<section",
                "<article",
            ];
            if HTML_MARKERS.iter().any(|m| lower.contains(m)) {
                return Confidence::NONE;
            }
            return Confidence::new(0.85);
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::int_opt(
                "indent",
                "Indent Spaces",
                "Spaces per XML nesting level",
                2,
                Some(1),
                Some(8),
            ),
            OptionSpec::bool_opt(
                "minify",
                "Minify",
                "Collapse inter-tag whitespace into a single line",
                false,
            ),
        ]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (Some("html"), Some("html"))
    }

    fn output_extension(&self, _options: &ToolOptions) -> &'static str {
        "xml"
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("<?xml version=\"1.0\"?><toolbox name=\"FerKit\"><engine>GPUI</engine><fps>120</fps></toolbox>"))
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
            return Err(ToolError::InvalidInput("empty XML input".to_owned()));
        }

        let minify = options.get_bool("minify", false);
        let indent_width = options.get_i64("indent", 2).clamp(1, 8) as usize;

        let mut reader = Reader::from_str(s);
        let cfg = reader.config_mut();
        cfg.check_end_names = true;
        cfg.check_comments = true;
        cfg.allow_unmatched_ends = false;

        let mut writer = if minify {
            Writer::new(Cursor::new(Vec::with_capacity(s.len())))
        } else {
            Writer::new_with_indent(
                Cursor::new(Vec::with_capacity(s.len() + 128)),
                b' ',
                indent_width,
            )
        };

        let mut open_tags: Vec<String> = Vec::new();
        let mut saw_markup = false;
        let mut event_count = 0usize;

        loop {
            event_count += 1;
            if event_count.is_multiple_of(512) {
                cancel.check()?;
            }
            match reader.read_event() {
                Ok(Event::Eof) => break,
                Ok(Event::Start(e)) => {
                    // Validate attribute syntax strictly.
                    for attr in e.attributes() {
                        attr.map_err(|err| {
                            ToolError::InvalidInput(format!(
                                "invalid XML attribute at byte {}: {err}",
                                reader.error_position()
                            ))
                        })?;
                    }
                    saw_markup = true;
                    let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                    open_tags.push(name);
                    writer
                        .write_event(Event::Start(e))
                        .map_err(|err| ToolError::Execution(format!("XML write failed: {err}")))?;
                }
                Ok(Event::Empty(e)) => {
                    for attr in e.attributes() {
                        attr.map_err(|err| {
                            ToolError::InvalidInput(format!(
                                "invalid XML attribute at byte {}: {err}",
                                reader.error_position()
                            ))
                        })?;
                    }
                    saw_markup = true;
                    writer
                        .write_event(Event::Empty(e))
                        .map_err(|err| ToolError::Execution(format!("XML write failed: {err}")))?;
                }
                Ok(Event::End(e)) => {
                    open_tags.pop();
                    writer
                        .write_event(Event::End(e))
                        .map_err(|err| ToolError::Execution(format!("XML write failed: {err}")))?;
                }
                Ok(Event::Text(e)) => {
                    // Skip indentation/newline whitespace between elements while preserving actual text nodes.
                    if e.iter().all(|b| b.is_ascii_whitespace()) {
                        continue;
                    }
                    writer
                        .write_event(Event::Text(e))
                        .map_err(|err| ToolError::Execution(format!("XML write failed: {err}")))?;
                }
                Ok(other) => {
                    if matches!(other, Event::Decl(_) | Event::DocType(_) | Event::PI(_)) {
                        saw_markup = true;
                    }
                    writer
                        .write_event(other)
                        .map_err(|err| ToolError::Execution(format!("XML write failed: {err}")))?;
                }
                Err(e) => {
                    return Err(ToolError::InvalidInput(format!(
                        "malformed XML at byte {}: {e}",
                        reader.error_position()
                    )));
                }
            }
        }

        if !saw_markup {
            return Err(ToolError::InvalidInput(
                "input does not contain any XML elements".to_owned(),
            ));
        }
        if let Some(unclosed) = open_tags.last() {
            return Err(ToolError::InvalidInput(format!(
                "unclosed XML element `<{unclosed}>` ({} unclosed tag(s))",
                open_tags.len()
            )));
        }

        let bytes = writer.into_inner().into_inner();
        let out = String::from_utf8(bytes)
            .map_err(|e| ToolError::Execution(format!("XML UTF-8 encoding error: {e}")))?;
        Ok(ToolOutput::text(out))
    }
}
