use super::table_tool::invalid;
use crate::tools::table::TableData;
use crate::{CancellationToken, ToolInput, ToolOptions, ToolResult};
use serde_json::Value;
use std::collections::HashSet;
use std::io::{self, BufRead, BufReader, Read};

pub(super) type Row = Vec<String>;
pub(super) struct Rows<'a> {
    pub headers: Row,
    reader: csv::Reader<BufReader<Box<dyn Read + 'a>>>,
}

impl<'a> Rows<'a> {
    pub fn new(input: &'a ToolInput, o: &ToolOptions) -> ToolResult<Self> {
        let reader: Box<dyn Read + 'a> = match input {
            ToolInput::File(path) => Box::new(std::fs::File::open(path).map_err(invalid)?),
            ToolInput::Stdin => Box::new(io::stdin()),
            ToolInput::Text(s) => Box::new(s.as_bytes()),
            ToolInput::Bytes(bytes) => Box::new(bytes.as_slice()),
            _ => Box::new(io::Cursor::new(input.try_to_bytes()?)),
        };
        let mut buffered = BufReader::with_capacity(65536, reader);
        let delimiter = match o.get_str("delimiter", "auto") {
            "tab" => b'\t',
            "semicolon" => b';',
            "pipe" => b'|',
            "comma" => b',',
            _ => sniff(buffered.fill_buf().map_err(invalid)?),
        };
        let header = o.get_bool("header", true);
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(delimiter)
            .has_headers(header)
            .from_reader(buffered);
        let first = reader.headers().map_err(invalid)?;
        if first.is_empty() {
            return Err(invalid("Empty table"));
        }
        let headers = if header {
            first.iter().map(str::to_owned).collect()
        } else {
            (1..=first.len()).map(|n| format!("column{n}")).collect()
        };
        Ok(Self { headers, reader })
    }
    pub fn records(&mut self) -> csv::StringRecordsIter<'_, BufReader<Box<dyn Read + 'a>>> {
        self.reader.records()
    }
}
fn sniff(bytes: &[u8]) -> u8 {
    let mut quoted = false;
    let mut counts = [0usize; 256];
    for &b in bytes {
        if b == b'"' {
            quoted = !quoted;
        }
        if !quoted {
            if matches!(b, b'\r' | b'\n') {
                break;
            }
            counts[b as usize] += 1;
        }
    }
    (*b"|;\t,")
        .into_iter()
        .max_by_key(|&b| counts[b as usize])
        .unwrap_or(b',')
}
pub(super) fn read_table(
    input: &ToolInput,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<TableData> {
    let mut source = Rows::new(input, o)?;
    let mut rows = Vec::new();
    for record in source.records() {
        cancel.check()?;
        rows.push(record.map_err(invalid)?.iter().map(str::to_owned).collect());
    }
    Ok(TableData {
        headers: source.headers,
        rows,
    })
}
pub(super) fn read_pair(
    input: &ToolInput,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<(TableData, TableData)> {
    let (left, right) = crate::tools::util::extract_pair(input)?;
    Ok((
        read_table(&ToolInput::Text(left), o, cancel)?,
        read_table(&ToolInput::Text(right), o, cancel)?,
    ))
}
pub(super) fn list(raw: &str) -> ToolResult<Vec<String>> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    if raw.starts_with('[') {
        let items: Vec<Value> = serde_json::from_str(raw).map_err(invalid)?;
        return items
            .into_iter()
            .map(|v| match v {
                Value::String(s) => Ok(s),
                Value::Number(n) => Ok(n.to_string()),
                _ => Err(invalid("Expected a column name or number")),
            })
            .collect();
    }
    Ok(raw.split(',').map(|v| v.trim().to_owned()).collect())
}
pub(super) fn index(headers: &[String], name: &str) -> ToolResult<usize> {
    let mut hits = headers
        .iter()
        .enumerate()
        .filter(|(_, h)| h.as_str() == name);
    if let Some((i, _)) = hits.next() {
        if hits.next().is_some() {
            return Err(invalid(format!("Ambiguous column {name}")));
        }
        return Ok(i);
    }
    name.parse::<usize>()
        .ok()
        .filter(|n| *n > 0 && *n <= headers.len())
        .map(|n| n - 1)
        .ok_or_else(|| invalid(format!("Unknown column {name}")))
}
pub(super) fn columns(headers: &[String], raw: &str) -> ToolResult<Vec<usize>> {
    let names = list(raw)?;
    if names.is_empty() {
        return Ok((0..headers.len()).collect());
    }
    let mut seen = HashSet::new();
    names
        .iter()
        .map(|name| {
            let i = index(headers, name)?;
            if !seen.insert(i) {
                return Err(invalid(format!("Duplicate selection {name}")));
            }
            Ok(i)
        })
        .collect()
}
pub(super) fn project(row: &[String], cols: &[usize]) -> Row {
    cols.iter().map(|&i| row[i].clone()).collect()
}
pub(super) fn number(s: &str) -> Option<f64> {
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}
