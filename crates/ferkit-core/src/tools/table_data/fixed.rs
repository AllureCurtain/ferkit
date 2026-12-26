use super::rows;
use super::table_tool::invalid;
use crate::{CancellationToken, ToolInput, ToolOptions, ToolOutput, ToolResult};
use serde_json::json;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

fn measure(s: &str, unit: &str) -> usize {
    match unit {
        "bytes" => s.len(),
        "chars" => s.chars().count(),
        _ => s.width(),
    }
}
fn split<'a>(line: &'a str, width: usize, unit: &str) -> ToolResult<(&'a str, &'a str)> {
    let at = match unit {
        "bytes" => width.min(line.len()),
        "chars" => line
            .char_indices()
            .nth(width)
            .map_or(line.len(), |(i, _)| i),
        _ => {
            let mut used = 0;
            let mut end = 0;
            for cluster in line.graphemes(true) {
                used += cluster.width();
                if used > width {
                    return Err(invalid("Field splits a wide character"));
                }
                end += cluster.len();
                if used == width {
                    break;
                }
            }
            end
        }
    };
    line.split_at_checked(at)
        .ok_or_else(|| invalid("Field splits a UTF-8 character"))
}
pub(super) fn convert(
    input: &ToolInput,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let widths = rows::list(o.get_str("widths", "[4,8]"))?
        .into_iter()
        .map(|s| s.parse::<usize>().map_err(invalid))
        .collect::<ToolResult<Vec<_>>>()?;
    if widths.is_empty()
        || widths.contains(&0)
        || widths.iter().copied().fold(0, usize::saturating_add) > 1024 * 1024
    {
        return Err(invalid(
            "Expected positive widths with total at most 1048576",
        ));
    }
    let unit = o.get_str("unit", "display");
    let text = input.try_borrow_text()?;
    let mut out = String::new();
    if o.get_str("direction", "decode") == "encode" {
        let mut csv = csv::ReaderBuilder::new()
            .has_headers(false)
            .from_reader(text.as_bytes());
        for (i, record) in csv.records().enumerate() {
            cancel.check()?;
            let row = record.map_err(invalid)?;
            if row.len() != widths.len() {
                return Err(invalid("Column count must match widths"));
            }
            if i > 0 {
                out.push('\n');
            }
            for (field, &width) in row.iter().zip(&widths) {
                let len = measure(field, unit);
                if len > width || field.contains(['\n', '\r']) {
                    return Err(invalid(format!("Field does not fit at record {}", i + 1)));
                }
                out.push_str(field);
                out.extend(std::iter::repeat_n(' ', width - len));
                if out.len() > 128 * 1024 * 1024 {
                    return Err(invalid("Fixed width output exceeds 128 MiB"));
                }
            }
        }
        return Ok(ToolOutput::text(out));
    }
    let mut writer = csv::Writer::from_writer(Vec::new());
    let mut count = 0;
    for (i, mut rest) in text.lines().enumerate() {
        cancel.check()?;
        for &width in &widths {
            let (field, tail) =
                split(rest, width, unit).map_err(|e| invalid(format!("Line {}: {e}", i + 1)))?;
            writer
                .write_field(field.trim_end_matches(' '))
                .map_err(invalid)?;
            rest = tail;
        }
        if !rest.is_empty() {
            return Err(invalid(format!("Line {} exceeds total width", i + 1)));
        }
        writer.write_record(None::<&[u8]>).map_err(invalid)?;
        count += 1;
    }
    out = String::from_utf8(writer.into_inner().map_err(invalid)?).map_err(invalid)?;
    out.pop();
    Ok(ToolOutput::with_structured(
        out,
        json!({"format":"csv","records":count}),
    ))
}
