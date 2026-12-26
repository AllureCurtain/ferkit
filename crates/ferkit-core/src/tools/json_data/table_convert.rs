//! Tabular Data Converter & Pretty Table Generator (`table-convert`):
//! Converts JSON arrays, CSV, TSV, and Markdown tables into Markdown, ASCII box, Unicode box,
//! HTML `<table>`, CSV, TSV, or JSON.

use std::collections::BTreeSet;

use crate::tools::table::{render_delimited, render_json, TableData};
use serde_json::{json, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Parses tabular data (JSON array, CSV, TSV, or GFM Markdown table) and formats it as
/// Markdown, ASCII box, Unicode box, HTML table, CSV, TSV, or JSON.
pub struct TableConvertTool;

impl Tool for TableConvertTool {
    fn id(&self) -> &'static str {
        "table-convert"
    }

    fn name(&self) -> &'static str {
        "Table Converter (MD / ASCII / HTML / CSV)"
    }

    fn summary(&self) -> &'static str {
        "Convert JSON, CSV, TSV, or Markdown tables into Markdown, ASCII/Unicode box, HTML, SQL INSERT, CSV, TSV, or JSON (with transpose)"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["md-table", "ascii-table", "markdown-table", "table"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "table",
            "markdown",
            "ascii",
            "unicode",
            "csv",
            "tsv",
            "html",
            "json",
            "sql",
            "insert",
            "transpose",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "from",
                "Input Format",
                "Source table format (`auto` detects JSON, Markdown table, TSV, or CSV)",
                vec!["auto", "json", "csv", "tsv", "excel-clipboard", "markdown"],
                "auto",
            ),
            OptionSpec::select_opt(
                "to",
                "Output Format",
                "Target table rendering format",
                vec![
                    "markdown",
                    "ascii",
                    "unicode",
                    "html",
                    "sql-insert",
                    "csv",
                    "tsv",
                    "excel-clipboard",
                    "latex",
                    "json",
                ],
                "markdown",
            ),
            OptionSpec::select_opt(
                "align",
                "Alignment",
                "Column alignment for Markdown / ASCII / Unicode tables",
                vec!["left", "center", "right"],
                "left",
            ),
            OptionSpec::bool_opt(
                "transpose",
                "Transpose Rows & Columns",
                "Swap rows and columns before rendering",
                false,
            ),
            OptionSpec::text_opt(
                "table_name",
                "SQL Table Name",
                "Destination table identifier used when Output Format is `sql-insert`",
                "records",
            ),
        ]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        let in_lang = match options.get_str("from", "auto") {
            "json" => Some("json"),
            "markdown" => Some("markdown"),
            _ => None,
        };
        let out_lang = match options.get_str("to", "markdown") {
            "json" => Some("json"),
            "markdown" => Some("markdown"),
            "html" => Some("html"),
            "sql-insert" => Some("sql"),
            _ => None,
        };
        (in_lang, out_lang)
    }

    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match options.get_str("to", "markdown") {
            "markdown" => "md",
            "html" => "html",
            "csv" => "csv",
            "tsv" | "excel-clipboard" => "tsv",
            "latex" => "tex",
            "json" => "json",
            "sql-insert" => "sql",
            _ => "txt",
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("[{\"tool\":\"json-diff\",\"category\":\"json-data\",\"two_pane\":true},{\"tool\":\"keygen\",\"category\":\"crypto-auth\",\"two_pane\":false}]"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_to_text()?;
        let from_opt = options.get_str("from", "auto");
        let to = options.get_str("to", "markdown");
        let align = options.get_str("align", "left");
        let transpose = options.get_bool("transpose", false);
        let table_name = options.get_str("table_name", "records").trim();
        let table_name = if table_name.is_empty() {
            "records"
        } else {
            table_name
        };

        let from = if from_opt == "auto" {
            detect_table_format(&raw)
        } else {
            from_opt
        };

        let mut table = match from {
            "json" => parse_json_table(&raw)?,
            "csv" => parse_delimited_table(&raw, b',')?,
            "tsv" => parse_delimited_table(&raw, b'\t')?,
            "excel-clipboard" => parse_cells(raw.trim_start_matches('\u{feff}'), b'\t', false)?,
            "markdown" => parse_markdown_table(&raw)?,
            other => {
                return Err(ToolError::InvalidOption {
                    key: "from".to_owned(),
                    reason: format!("unsupported input format `{other}`"),
                });
            }
        };

        if transpose {
            table = transpose_table(&table);
        }

        cancel.check()?;
        let rendered = match to {
            "markdown" => render_markdown(&table, align),
            "ascii" => render_box(&table, align, false),
            "unicode" => render_box(&table, align, true),
            "html" => render_html(&table),
            "sql-insert" => render_sql_insert(&table, table_name),
            "csv" => render_delimited(&table, b',')?,
            "tsv" => render_delimited(&table, b'\t')?,
            "excel-clipboard" => crate::tools::table::render_excel_clipboard(&table)?,
            "latex" => render_latex(&table, align),
            "json" => render_json(&table)?,
            other => {
                return Err(ToolError::InvalidOption {
                    key: "to".to_owned(),
                    reason: format!("unsupported output format `{other}`"),
                });
            }
        };

        Ok(ToolOutput::with_structured(
            rendered,
            json!({
                "from": from,
                "to": to,
                "columns": table.headers.len(),
                "rows": table.rows.len(),
                "headers": table.headers,
            }),
        ))
    }
}

fn detect_table_format(raw: &str) -> &'static str {
    let t = raw.trim();
    if t.starts_with('[') || t.starts_with('{') {
        return "json";
    }
    let lines: Vec<&str> = t.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.len() >= 2
        && lines[0].contains('|')
        && lines[1]
            .trim()
            .chars()
            .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
    {
        return "markdown";
    }
    if lines.first().is_some_and(|l| l.contains('\t')) {
        return "tsv";
    }
    "csv"
}

fn parse_json_table(raw: &str) -> ToolResult<TableData> {
    let val: Value = serde_json::from_str(raw)
        .map_err(|e| ToolError::InvalidInput(format!("invalid JSON table: {e}")))?;
    let arr = match val {
        Value::Array(a) => a,
        Value::Object(m) => vec![Value::Object(m)],
        _ => {
            return Err(ToolError::InvalidInput(
                "JSON table input must be an array of objects or an object".to_owned(),
            ));
        }
    };
    if arr.is_empty() {
        return Err(ToolError::InvalidInput("JSON array is empty".to_owned()));
    }

    let mut headers: Vec<String> = Vec::new();
    let mut seen = BTreeSet::new();
    for item in &arr {
        if let Some(obj) = item.as_object() {
            for k in obj.keys() {
                if seen.insert(k.clone()) {
                    headers.push(k.clone());
                }
            }
        }
    }
    if headers.is_empty() {
        headers.push("value".to_owned());
        let rows = arr.iter().map(|v| vec![value_to_cell(v)]).collect();
        return Ok(TableData { headers, rows });
    }

    let mut rows = Vec::with_capacity(arr.len());
    for item in &arr {
        let mut row = Vec::with_capacity(headers.len());
        if let Some(obj) = item.as_object() {
            for h in &headers {
                row.push(obj.get(h).map(value_to_cell).unwrap_or_default());
            }
        } else {
            row.push(value_to_cell(item));
            row.resize(headers.len(), String::new());
        }
        rows.push(row);
    }
    Ok(TableData { headers, rows })
}

fn value_to_cell(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

fn parse_delimited_table(raw: &str, delim: u8) -> ToolResult<TableData> {
    parse_cells(raw, delim, true)
}
fn parse_cells(raw: &str, delim: u8, trim: bool) -> ToolResult<TableData> {
    let cell = |s: &str| {
        if trim {
            s.trim().to_owned()
        } else {
            s.to_owned()
        }
    };
    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(delim)
        .flexible(true)
        .from_reader(raw.as_bytes());
    let headers: Vec<String> = rdr
        .headers()
        .map_err(|e| ToolError::InvalidInput(format!("table header parse error: {e}")))?
        .iter()
        .map(cell)
        .collect();
    if headers.is_empty() {
        return Err(ToolError::InvalidInput("empty delimited table".to_owned()));
    }
    let mut rows = Vec::new();
    for rec in rdr.records() {
        let rec =
            rec.map_err(|e| ToolError::InvalidInput(format!("table row parse error: {e}")))?;
        let mut row: Vec<String> = rec.iter().map(cell).collect();
        row.resize(headers.len(), String::new());
        rows.push(row);
    }
    Ok(TableData { headers, rows })
}

fn render_latex(table: &TableData, align: &str) -> String {
    let col = match align {
        "right" => "r",
        "center" => "c",
        _ => "l",
    };
    let mut out = format!(
        "\\begin{{tabular}}{{{}}}\n",
        col.repeat(table.headers.len())
    );
    for (i, row) in std::iter::once(&table.headers)
        .chain(&table.rows)
        .enumerate()
    {
        for (j, cell) in row.iter().enumerate() {
            if j > 0 {
                out.push_str(" & ");
            }
            for ch in cell.chars() {
                match ch {
                    '\\' => out.push_str(r"\textbackslash{}"),
                    '^' => out.push_str(r"\textasciicircum{}"),
                    '~' => out.push_str(r"\textasciitilde{}"),
                    '&' | '%' | '$' | '#' | '_' | '{' | '}' => {
                        out.push('\\');
                        out.push(ch);
                    }
                    '\n' | '\r' => out.push(' '),
                    _ => out.push(ch),
                }
            }
        }
        out.push_str(" \\\\\n");
        if i == 0 {
            out.push_str("\\hline\n");
        }
    }
    out.push_str(r"\end{tabular}");
    out
}
fn parse_markdown_table(raw: &str) -> ToolResult<TableData> {
    let lines: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.len() < 2 {
        return Err(ToolError::InvalidInput(
            "Markdown table must have at least a header row and separator row".to_owned(),
        ));
    }
    let split_row = |line: &str| -> Vec<String> {
        let stripped = line.trim().trim_start_matches('|').trim_end_matches('|');
        stripped.split('|').map(|c| c.trim().to_owned()).collect()
    };
    let headers = split_row(lines[0]);
    let mut rows = Vec::new();
    for line in &lines[2..] {
        let mut row = split_row(line);
        row.resize(headers.len(), String::new());
        rows.push(row);
    }
    Ok(TableData { headers, rows })
}

/// Computes East Asian terminal display width (CJK, Hangul, Kana, Fullwidth, Emoji = 2 cols;
/// combining marks = 0; standard Latin/ASCII = 1) so multi-language tables align cleanly.
fn char_display_width(c: char) -> usize {
    let cp = c as u32;
    if c.is_control()
        || (0x0300..=0x036f).contains(&cp)
        || (0x1ab0..=0x1aff).contains(&cp)
        || (0x1dc0..=0x1dff).contains(&cp)
        || (0x20d0..=0x20ff).contains(&cp)
        || (0xfe20..=0xfe2f).contains(&cp)
        || cp == 0x200d
        || (0xfe00..=0xfe0f).contains(&cp)
    {
        return 0;
    }
    if (0x1100..=0x115f).contains(&cp)
        || (0x2329..=0x232a).contains(&cp)
        || (0x2e80..=0x303e).contains(&cp)
        || (0x3040..=0x33ff).contains(&cp)
        || (0x3400..=0x4dbf).contains(&cp)
        || (0x4e00..=0xa4cf).contains(&cp)
        || (0xa960..=0xa97f).contains(&cp)
        || (0xac00..=0xd7a3).contains(&cp)
        || (0xf900..=0xfaff).contains(&cp)
        || (0xfe10..=0xfe19).contains(&cp)
        || (0xfe30..=0xfe6f).contains(&cp)
        || (0xff00..=0xff60).contains(&cp)
        || (0xffe0..=0xffe6).contains(&cp)
        || (0x1f300..=0x1faff).contains(&cp)
        || (0x20000..=0x3fffd).contains(&cp)
    {
        return 2;
    }
    1
}

fn str_display_width(s: &str) -> usize {
    s.chars().map(char_display_width).sum()
}

fn column_widths(table: &TableData) -> Vec<usize> {
    let mut widths: Vec<usize> = table
        .headers
        .iter()
        .map(|h| str_display_width(h).max(3))
        .collect();
    for row in &table.rows {
        for (i, cell) in row.iter().enumerate() {
            if let Some(w) = widths.get_mut(i) {
                *w = (*w).max(str_display_width(cell));
            }
        }
    }
    widths
}

fn pad_cell(text: &str, width: usize, align: &str) -> String {
    let len = str_display_width(text);
    if len >= width {
        return text.to_owned();
    }
    let diff = width - len;
    match align {
        "right" => format!("{}{}", " ".repeat(diff), text),
        "center" => {
            let left = diff / 2;
            let right = diff - left;
            format!("{}{}{}", " ".repeat(left), text, " ".repeat(right))
        }
        _ => format!("{}{}", text, " ".repeat(diff)),
    }
}

fn render_markdown(table: &TableData, align: &str) -> String {
    let widths = column_widths(table);
    let mut lines = Vec::with_capacity(table.rows.len() + 2);
    let header_cells: Vec<String> = table
        .headers
        .iter()
        .enumerate()
        .map(|(i, h)| pad_cell(&h.replace('|', "\\|"), widths[i], align))
        .collect();
    lines.push(format!("| {} |", header_cells.join(" | ")));

    let sep_cells: Vec<String> = widths
        .iter()
        .map(|&w| match align {
            "right" => format!("{}:", "-".repeat(w.saturating_sub(1).max(2))),
            "center" => format!(":{}:", "-".repeat(w.saturating_sub(2).max(1))),
            _ => "-".repeat(w.max(3)),
        })
        .collect();
    lines.push(format!("| {} |", sep_cells.join(" | ")));

    for row in &table.rows {
        let cells: Vec<String> = widths
            .iter()
            .enumerate()
            .map(|(i, &w)| {
                let raw = row.get(i).map(String::as_str).unwrap_or("");
                pad_cell(&raw.replace('|', "\\|"), w, align)
            })
            .collect();
        lines.push(format!("| {} |", cells.join(" | ")));
    }
    lines.join("\n")
}

fn render_box(table: &TableData, align: &str, unicode: bool) -> String {
    let widths = column_widths(table);
    let (tl, tm, tr, ml, mm, mr, bl, bm, br, h, v) = if unicode {
        ("┌", "┬", "┐", "├", "┼", "┤", "└", "┴", "┘", "─", "│")
    } else {
        ("+", "+", "+", "+", "+", "+", "+", "+", "+", "-", "|")
    };
    let rule = |l: &str, m: &str, r: &str| -> String {
        let segs: Vec<String> = widths.iter().map(|&w| h.repeat(w + 2)).collect();
        format!("{l}{}{r}", segs.join(m))
    };
    let row_line = |cells: &[String]| -> String {
        let formatted: Vec<String> = widths
            .iter()
            .enumerate()
            .map(|(i, &w)| {
                let raw = cells.get(i).map(String::as_str).unwrap_or("");
                format!(" {} ", pad_cell(raw, w, align))
            })
            .collect();
        format!("{v}{}{v}", formatted.join(v))
    };

    let mut lines = Vec::with_capacity(table.rows.len() + 4);
    lines.push(rule(tl, tm, tr));
    lines.push(row_line(&table.headers));
    lines.push(rule(ml, mm, mr));
    for row in &table.rows {
        lines.push(row_line(row));
    }
    lines.push(rule(bl, bm, br));
    lines.join("\n")
}

fn render_html(table: &TableData) -> String {
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let mut out = String::from("<table>\n  <thead>\n    <tr>\n");
    for h in &table.headers {
        out.push_str(&format!("      <th>{}</th>\n", esc(h)));
    }
    out.push_str("    </tr>\n  </thead>\n  <tbody>\n");
    for row in &table.rows {
        out.push_str("    <tr>\n");
        for i in 0..table.headers.len() {
            let cell = row.get(i).map(String::as_str).unwrap_or("");
            out.push_str(&format!("      <td>{}</td>\n", esc(cell)));
        }
        out.push_str("    </tr>\n");
    }
    out.push_str("  </tbody>\n</table>");
    out
}

fn transpose_table(table: &TableData) -> TableData {
    let mut new_headers = Vec::with_capacity(table.rows.len() + 1);
    new_headers.push("field".to_owned());
    for i in 0..table.rows.len() {
        new_headers.push(format!("row_{}", i + 1));
    }
    let mut new_rows = Vec::with_capacity(table.headers.len());
    for (ci, header) in table.headers.iter().enumerate() {
        let mut r = Vec::with_capacity(table.rows.len() + 1);
        r.push(header.clone());
        for row in &table.rows {
            r.push(row.get(ci).cloned().unwrap_or_default());
        }
        new_rows.push(r);
    }
    TableData {
        headers: new_headers,
        rows: new_rows,
    }
}

fn render_sql_insert(table: &TableData, table_name: &str) -> String {
    let cols = table
        .headers
        .iter()
        .map(|h| {
            let clean = h.replace('"', "\"\"");
            if clean.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !clean.is_empty() {
                clean
            } else {
                format!("\"{clean}\"")
            }
        })
        .collect::<Vec<_>>()
        .join(", ");

    let mut stmts = Vec::with_capacity(table.rows.len());
    for row in &table.rows {
        let vals = (0..table.headers.len())
            .map(|i| {
                let raw = row.get(i).map(String::as_str).unwrap_or("").trim();
                if raw.is_empty() || raw.eq_ignore_ascii_case("null") {
                    "NULL".to_owned()
                } else if raw.eq_ignore_ascii_case("true") || raw.eq_ignore_ascii_case("false") {
                    raw.to_ascii_uppercase()
                } else if raw.parse::<i64>().is_ok()
                    || (raw.parse::<f64>().is_ok() && !raw.starts_with('0'))
                {
                    raw.to_owned()
                } else {
                    format!("'{}'", raw.replace('\'', "''"))
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        stmts.push(format!(
            "INSERT INTO {table_name} ({cols}) VALUES ({vals});"
        ));
    }
    stmts.join("\n")
}
