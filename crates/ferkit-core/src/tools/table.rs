//! Shared cell representation and lossless exports for delimited data.
use crate::{ToolError, ToolResult};
use serde_json::{Map, Value};

pub(super) struct TableData {
    pub(super) headers: Vec<String>,
    pub(super) rows: Vec<Vec<String>>,
}

pub(super) fn render_delimited(table: &TableData, delim: u8) -> ToolResult<String> {
    write_cells(table, delim, csv::Terminator::Any(b'\n'))
}
#[cfg(feature = "json-data")]
pub(super) fn render_excel_clipboard(table: &TableData) -> ToolResult<String> {
    write_cells(table, b'\t', csv::Terminator::CRLF)
}
fn write_cells(table: &TableData, delim: u8, terminator: csv::Terminator) -> ToolResult<String> {
    let mut wtr = csv::WriterBuilder::new()
        .terminator(terminator)
        .delimiter(delim)
        .from_writer(Vec::new());
    wtr.write_record(&table.headers)
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    for row in &table.rows {
        wtr.write_record(row)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
    }
    let bytes = wtr
        .into_inner()
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    String::from_utf8(bytes)
        .map(|s| {
            s.strip_suffix("\r\n")
                .or_else(|| s.strip_suffix('\n'))
                .unwrap_or(&s)
                .to_owned()
        })
        .map_err(|e| ToolError::Execution(e.to_string()))
}

pub(super) fn render_json(table: &TableData) -> ToolResult<String> {
    let mut arr = Vec::with_capacity(table.rows.len());
    for row in &table.rows {
        let mut obj = Map::new();
        for (i, h) in table.headers.iter().enumerate() {
            let cell = row.get(i).cloned().unwrap_or_default();
            obj.insert(h.clone(), Value::String(cell));
        }
        arr.push(Value::Object(obj));
    }
    serde_json::to_string_pretty(&arr).map_err(|e| ToolError::Execution(e.to_string()))
}
