use super::*;
use quick_xml::{
    events::{BytesStart, Event},
    Reader, Writer,
};
use svgtypes::{PathParser, PathSegment::*};

fn path_data(data: &str, precision: usize) -> ToolResult<String> {
    let mut result = String::new();
    for part in PathParser::from(data) {
        let part = part.map_err(invalid)?;
        let (command, values): (char, &[f64]) = match part {
            MoveTo { x, y, .. } => ('M', &[x, y]),
            LineTo {
                abs: false,
                x,
                y: 0.0,
            } => ('h', &[x]),
            LineTo {
                abs: false,
                x: 0.0,
                y,
            } => ('v', &[y]),
            LineTo { x, y, .. } => ('L', &[x, y]),
            HorizontalLineTo { x, .. } => ('H', &[x]),
            VerticalLineTo { y, .. } => ('V', &[y]),
            CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
                ..
            } => ('C', &[x1, y1, x2, y2, x, y]),
            SmoothCurveTo { x2, y2, x, y, .. } => ('S', &[x2, y2, x, y]),
            Quadratic { x1, y1, x, y, .. } => ('Q', &[x1, y1, x, y]),
            SmoothQuadratic { x, y, .. } => ('T', &[x, y]),
            EllipticalArc {
                rx,
                ry,
                x_axis_rotation,
                large_arc,
                sweep,
                x,
                y,
                ..
            } => (
                'A',
                &[
                    rx,
                    ry,
                    x_axis_rotation,
                    u8::from(large_arc) as f64,
                    u8::from(sweep) as f64,
                    x,
                    y,
                ],
            ),
            ClosePath { .. } => ('Z', &[]),
        };
        result.push(if part.is_abs() {
            command
        } else {
            command.to_ascii_lowercase()
        });
        for (i, n) in values.iter().enumerate() {
            if !n.is_finite() || n.abs() > 1e15 {
                return Err(invalid("Path coordinate outside supported range"));
            }
            let formatted = format!("{n:.precision$}");
            let value = if precision == 0 {
                formatted.as_str()
            } else {
                formatted.trim_end_matches('0').trim_end_matches('.')
            };
            if i != 0 {
                result.push(' ');
            }
            result.push_str(if value == "-0" { "0" } else { value });
        }
    }
    Ok(result)
}
fn compact_tag(tag: &BytesStart<'_>, precision: usize) -> ToolResult<BytesStart<'static>> {
    let mut clean = BytesStart::new(
        std::str::from_utf8(tag.name().as_ref())
            .map_err(invalid)?
            .to_string(),
    );
    for attr in tag.attributes() {
        let a = attr.map_err(invalid)?;
        if tag.local_name().as_ref() == b"path" && a.key.as_ref() == b"d" {
            let data = path_data(std::str::from_utf8(&a.value).map_err(invalid)?, precision)?;
            clean.push_attribute(("d", data.as_str()));
        } else {
            // Decode the original quote style before the writer switches to double quotes.
            let key = std::str::from_utf8(a.key.as_ref()).map_err(invalid)?;
            let value =
                quick_xml::escape::unescape(std::str::from_utf8(&a.value).map_err(invalid)?)
                    .map_err(invalid)?;
            clean.push_attribute((key, value.as_ref()));
        }
    }
    Ok(clean)
}

pub(super) fn optimize(
    raw: &str,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let mut reader = Reader::from_str(raw);
    let mut writer = Writer::new(Vec::new());
    let precision = o.get_i64("precision", 3).clamp(0, 12) as usize;
    let strip = o.get_bool("remove_metadata", true);
    let mut root = false;
    let mut depth = 0;
    let mut preserve_until = None;
    loop {
        cancel.check()?;
        let event = reader.read_event().map_err(invalid)?;
        let event = match event {
            Event::Eof => break,
            Event::DocType(_) => return Err(invalid("SVG DTDs are disabled")),
            Event::Comment(_) if strip => continue,
            Event::Start(ref tag) | Event::Empty(ref tag) => {
                let empty = matches!(event, Event::Empty(_));
                let name = tag.local_name();
                if depth == 0 {
                    if root || name.as_ref() != b"svg" {
                        return Err(invalid("Expected one SVG root element"));
                    }
                    root = true;
                }
                if strip && name.as_ref() == b"metadata" {
                    if !empty {
                        reader.read_to_end(tag.name()).map_err(invalid)?;
                    }
                    continue;
                }
                let node = compact_tag(tag, precision)?;
                if empty {
                    Event::Empty(node)
                } else {
                    depth += 1;
                    if preserve_until.is_none()
                        && (matches!(
                            name.as_ref(),
                            b"text"
                                | b"tspan"
                                | b"style"
                                | b"title"
                                | b"desc"
                                | b"foreignObject"
                                | b"script"
                        ) || tag
                            .try_get_attribute("xml:space")
                            .map_err(invalid)?
                            .is_some())
                    {
                        preserve_until = Some(depth);
                    }
                    Event::Start(node)
                }
            }
            Event::End(_) => {
                if preserve_until == Some(depth) {
                    preserve_until = None;
                }
                depth -= 1;
                event
            }
            Event::Text(ref text)
                if preserve_until.is_none() && text.iter().all(u8::is_ascii_whitespace) =>
            {
                continue
            }
            Event::Text(_) | Event::CData(_) if depth == 0 => {
                return Err(invalid("Text outside SVG root"))
            }
            _ => event,
        };
        writer.write_event(event).map_err(invalid)?;
    }
    if !root || depth != 0 {
        return Err(invalid("Missing or unclosed SVG root"));
    }
    let text = String::from_utf8(writer.into_inner()).map_err(invalid)?;
    let data = json!({"original_bytes":raw.len(),"output_bytes":text.len(),"bytes_saved":raw.len() as i64-text.len() as i64});
    Ok(ToolOutput::with_structured(text, data))
}
