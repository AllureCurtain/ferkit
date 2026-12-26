use super::rows::read_table;
use super::table_tool::{file_data, invalid, report};
use crate::tools::table::{render_delimited, render_json, TableData};
use crate::{CancellationToken, ToolInput, ToolOptions, ToolOutput, ToolResult};
use calamine::{Data, Reader, Sheets};
use serde_json::json;
use std::io::{Cursor, Read, Write};

fn address(raw: &str) -> ToolResult<(u32, u32)> {
    let text = raw.trim().to_ascii_uppercase();
    let split = text.bytes().take_while(u8::is_ascii_alphabetic).count();
    let (name, row) = text.split_at(split);
    if name.is_empty() || name.len() > 3 {
        return Err(invalid("Invalid A1 column"));
    }
    let col = name
        .bytes()
        .fold(0u32, |n, b| n * 26 + u32::from(b - b'A') + 1);
    let row = row.parse::<u32>().map_err(invalid)?;
    if !(1..=1048576).contains(&row) || col > 16384 {
        return Err(invalid("Cell outside spreadsheet limits"));
    }
    Ok((row - 1, col - 1))
}
fn validate_zip_bounds(
    bytes: &[u8],
    max_entries: usize,
    max_bytes: u64,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(invalid)?;
    if archive.len() > max_entries {
        return Err(invalid(format!(
            "Spreadsheet archive exceeds {max_entries} entries"
        )));
    }
    let mut declared_total: u64 = 0;
    for i in 0..archive.len() {
        cancel.check()?;
        let entry = archive.by_index_raw(i).map_err(invalid)?;
        declared_total = declared_total
            .checked_add(entry.size())
            .ok_or_else(|| invalid("Spreadsheet uncompressed size overflow"))?;
        if declared_total > max_bytes {
            return Err(invalid("Spreadsheet uncompressed content exceeds limit"));
        }
    }
    let mut actual_total: u64 = 0;
    let mut buf = [0u8; 32 * 1024];
    for i in 0..archive.len() {
        cancel.check()?;
        let mut entry = archive.by_index(i).map_err(invalid)?;
        loop {
            cancel.check()?;
            let n = entry.read(&mut buf).map_err(invalid)?;
            if n == 0 {
                break;
            }
            actual_total = actual_total
                .checked_add(n as u64)
                .ok_or_else(|| invalid("Spreadsheet uncompressed size overflow"))?;
            if actual_total > max_bytes {
                return Err(invalid("Spreadsheet uncompressed content exceeds limit"));
            }
        }
    }
    Ok(())
}

fn validate_zip_spreadsheet(bytes: &[u8], cancel: &CancellationToken) -> ToolResult<()> {
    if !bytes.starts_with(b"PK") {
        return Ok(());
    }
    validate_zip_bounds(bytes, 10_000, 128 * 1024 * 1024, cancel)
}

fn load(
    bytes: Vec<u8>,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<(TableData, String)> {
    validate_zip_spreadsheet(&bytes, cancel)?;
    let mut workbook = calamine::open_workbook_auto_from_rs(Cursor::new(bytes)).map_err(invalid)?;
    let names = workbook.sheet_names();
    let key = o.get_str("sheet", "");
    let name = if key.is_empty() {
        names.first()
    } else {
        names
            .iter()
            .find(|s| s.as_str() == key)
            .or_else(|| names.get(key.parse::<usize>().ok()?.checked_sub(1)?))
    }
    .ok_or_else(|| {
        invalid(format!(
            "Worksheet {key:?} not found, available sheets: {names:?}"
        ))
    })?;
    let values = workbook.worksheet_range(name).map_err(invalid)?;
    let formulas = o
        .get_bool("formulas", false)
        .then(|| workbook.worksheet_formula(name))
        .transpose()
        .map_err(invalid)?;
    let merges = match &mut workbook {
        Sheets::Xlsx(book) => book.merge_cells_by_sheet_name(name).map_err(invalid)?,
        Sheets::Xls(book) => book.merge_cells_by_sheet_name(name).map_err(invalid)?,
        _ => vec![],
    };
    let range = o.get_str("range", "").trim();
    let ((r0, c0), (r1, c1)) = if range.is_empty() {
        let mut start = values.start();
        let mut end = values.end();
        if let Some(f) = &formulas {
            if let (Some((a, b)), Some((c, d))) = (f.start(), f.end()) {
                let (x, y) = start.unwrap_or((a, b));
                let (z, w) = end.unwrap_or((c, d));
                start = Some((a.min(x), b.min(y)));
                end = Some((c.max(z), d.max(w)));
            }
        }
        (
            start.ok_or_else(|| invalid("Empty sheet"))?,
            end.ok_or_else(|| invalid("Empty sheet"))?,
        )
    } else {
        let (a, b) = range.split_once(':').unwrap_or((range, range));
        (address(a)?, address(b)?)
    };
    if r0 > r1 || c0 > c1 || u64::from(r1 - r0 + 1) * u64::from(c1 - c0 + 1) > 4_000_000 {
        return Err(invalid("Invalid range or more than 4 million cells"));
    }
    let mut rows = Vec::new();
    for r in r0..=r1 {
        cancel.check()?;
        let mut row = vec![];
        for c in c0..=c1 {
            if let Some(f) = formulas
                .as_ref()
                .and_then(|x| x.get_value((r, c)))
                .filter(|s| !s.is_empty())
            {
                row.push(format!("={}", f.trim_start_matches('=')));
                continue;
            }
            row.push(
                values
                    .get_value((r, c))
                    .map(format_cell)
                    .unwrap_or_default(),
            );
        }
        rows.push(row);
    }
    let mut merged = 0u64;
    for m in merges {
        cancel.check()?;
        let Some(cell) = values.get_value(m.start) else {
            continue;
        };
        let formatted = format_cell(cell);
        for r in r0.max(m.start.0)..=r1.min(m.end.0) {
            for c in c0.max(m.start.1)..=c1.min(m.end.1) {
                merged += 1;
                if merged > 4000000 {
                    return Err(invalid("Too many merged cells"));
                }
                if (r, c) != m.start {
                    rows[(r - r0) as usize][(c - c0) as usize] = formatted.clone();
                }
            }
        }
    }
    Ok((
        TableData {
            headers: rows.remove(0),
            rows,
        },
        name.clone(),
    ))
}

fn format_cell(v: &Data) -> String {
    match v {
        Data::DateTime(dt) if !dt.is_duration() => dt
            .as_datetime()
            .map(|d| d.to_string())
            .unwrap_or_else(|| dt.to_string()),
        _ => v.to_string(),
    }
}

fn xlsx(table: &TableData, name: &str, cancel: &CancellationToken) -> ToolResult<Vec<u8>> {
    if table.headers.len() > 16384 || table.rows.len() >= 1048576 {
        return Err(invalid("Table exceeds XLSX dimensions"));
    }
    let mut workbook = rust_xlsxwriter::Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name(name).map_err(invalid)?;
    for (r, row) in std::iter::once(&table.headers)
        .chain(&table.rows)
        .enumerate()
    {
        cancel.check()?;
        for (c, cell) in row.iter().enumerate() {
            sheet
                .write_string(r as u32, c as u16, cell)
                .map_err(invalid)?;
        }
    }
    workbook.save_to_buffer().map_err(invalid)
}
const ODS: &str = "application/vnd.oasis.opendocument.spreadsheet";
fn ods(table: &TableData, name: &str, cancel: &CancellationToken) -> ToolResult<Vec<u8>> {
    use quick_xml::escape::escape;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let plain = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    archive.start_file("mimetype", plain).map_err(invalid)?;
    archive.write_all(ODS.as_bytes()).map_err(invalid)?;
    let compressed = plain.compression_method(CompressionMethod::Deflated);
    archive
        .start_file("META-INF/manifest.xml", compressed)
        .map_err(invalid)?;
    write!(archive,r#"<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:media-type="{ODS}"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>"#).map_err(invalid)?;
    archive
        .start_file("content.xml", compressed)
        .map_err(invalid)?;
    write!(archive,r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" office:version="1.3"><office:body><office:spreadsheet><table:table table:name="{}">"#,escape(name)).map_err(invalid)?;
    for row in std::iter::once(&table.headers).chain(&table.rows) {
        cancel.check()?;
        write!(archive, "<table:table-row>").map_err(invalid)?;
        for cell in row {
            write!(archive,r#"<table:table-cell office:value-type="string"><text:p>{}</text:p></table:table-cell>"#,escape(cell.as_str())).map_err(invalid)?;
        }
        write!(archive, "</table:table-row>").map_err(invalid)?;
    }
    write!(
        archive,
        "</table:table></office:spreadsheet></office:body></office:document-content>"
    )
    .map_err(invalid)?;
    Ok(archive.finish().map_err(invalid)?.into_inner())
}

pub(super) fn convert(
    input: &ToolInput,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let bytes = file_data(input, o)?;
    let (table, name) =
        if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"\xd0\xcf\x11\xe0") {
            load(bytes, o, cancel)?
        } else {
            if !o.get_str("range", "").is_empty() {
                return Err(invalid("Cell range requires a workbook"));
            }
            let sheet = match o.get_str("sheet", "") {
                "" => "Sheet1",
                s => s,
            };
            (
                read_table(&ToolInput::Bytes(bytes), o, cancel)?,
                sheet.to_string(),
            )
        };
    let to = o.get_str("to", "csv");
    let mut info =
        json!({"sheet":name,"headers":table.headers,"rows":table.rows.len(),"format":to});
    if to == "json" {
        if table
            .headers
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
            != table.headers.len()
        {
            return Err(invalid("JSON export requires unique headers"));
        }
        return Ok(ToolOutput::with_structured(render_json(&table)?, info));
    }
    if to == "csv" {
        return Ok(ToolOutput::with_structured(
            render_delimited(&table, b',')?,
            info,
        ));
    }
    let (bytes, mime) = if to == "xlsx" {
        (
            xlsx(&table, &name, cancel)?,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        )
    } else {
        (ods(&table, &name, cancel)?, ODS)
    };
    info["byte_length"] = json!(bytes.len());
    Ok(report(info)?.with_binary(bytes, mime))
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    fn make_deflated_zip(payload: &[u8]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        writer.start_file("sheet.xml", opts).unwrap();
        writer.write_all(payload).unwrap();
        writer.finish().unwrap().into_inner()
    }

    fn spoof_declared_uncompressed_size(zip_bytes: &mut [u8], fake_size: u32) {
        let le = fake_size.to_le_bytes();
        if let Some(pos) = zip_bytes.windows(4).position(|w| w == b"PK\x03\x04") {
            if pos + 26 <= zip_bytes.len() {
                zip_bytes[pos + 22..pos + 26].copy_from_slice(&le);
            }
        }
        if let Some(pos) = zip_bytes.windows(4).position(|w| w == b"PK\x01\x02") {
            if pos + 28 <= zip_bytes.len() {
                zip_bytes[pos + 24..pos + 28].copy_from_slice(&le);
            }
        }
    }

    #[test]
    fn validate_zip_bounds_rejects_streaming_decompression_and_spoofed_headers() {
        let ok_zip = make_deflated_zip(&vec![0u8; 2048]);
        assert!(validate_zip_bounds(&ok_zip, 10, 4096, &CancellationToken::new()).is_ok());

        let bomb_zip = make_deflated_zip(&vec![0u8; 64 * 1024]);
        assert!(validate_zip_bounds(&bomb_zip, 10, 4096, &CancellationToken::new()).is_err());

        let mut spoofed_zip = make_deflated_zip(&vec![0u8; 64 * 1024]);
        spoof_declared_uncompressed_size(&mut spoofed_zip, 16);
        assert!(validate_zip_bounds(&spoofed_zip, 10, 4096, &CancellationToken::new()).is_err());
    }
}
