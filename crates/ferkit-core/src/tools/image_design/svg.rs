use super::design::invalid;
use crate::{CancellationToken, ToolOptions, ToolOutput, ToolResult};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, Writer};
use serde_json::json;
use svgtypes::{PathParser, PathSegment};

fn path_data(data: &str, precision: usize) -> ToolResult<String> {
    let mut result = String::new();
    for part in PathParser::from(data) {
        let part = part.map_err(invalid)?;
        let (command, values): (char, &[f64]) = match part {
            PathSegment::MoveTo { x, y, .. } => ('M', &[x, y]),
            PathSegment::LineTo {
                abs: false,
                x,
                y: 0.0,
            } => ('h', &[x]),
            PathSegment::LineTo {
                abs: false,
                x: 0.0,
                y,
            } => ('v', &[y]),
            PathSegment::LineTo { x, y, .. } => ('L', &[x, y]),
            PathSegment::HorizontalLineTo { x, .. } => ('H', &[x]),
            PathSegment::VerticalLineTo { y, .. } => ('V', &[y]),
            PathSegment::CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
                ..
            } => ('C', &[x1, y1, x2, y2, x, y]),
            PathSegment::SmoothCurveTo { x2, y2, x, y, .. } => ('S', &[x2, y2, x, y]),
            PathSegment::Quadratic { x1, y1, x, y, .. } => ('Q', &[x1, y1, x, y]),
            PathSegment::SmoothQuadratic { x, y, .. } => ('T', &[x, y]),
            PathSegment::EllipticalArc {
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
            PathSegment::ClosePath { .. } => ('Z', &[]),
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
fn is_unit_opacity(value: &str) -> bool {
    let v = value.trim();
    matches!(v, "1" | "1.0" | "100%")
        || v.parse::<f64>()
            .is_ok_and(|n| (n - 1.0).abs() < f64::EPSILON)
}

fn normalize_number_list(value: &str) -> String {
    value
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn collapse_ws(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn compact_tag(tag: &BytesStart<'_>, precision: usize) -> ToolResult<BytesStart<'static>> {
    let mut clean = BytesStart::new(
        std::str::from_utf8(tag.name().as_ref())
            .map_err(invalid)?
            .to_string(),
    );
    let is_svg = tag.local_name().as_ref() == b"svg";
    let is_path = tag.local_name().as_ref() == b"path";
    for attr in tag.attributes() {
        let a = attr.map_err(invalid)?;
        if is_path && a.key.as_ref() == b"d" {
            let data = path_data(std::str::from_utf8(&a.value).map_err(invalid)?, precision)?;
            clean.push_attribute(("d", data.as_str()));
            continue;
        }
        // Decode the original quote style before the writer switches to double quotes.
        let key = std::str::from_utf8(a.key.as_ref()).map_err(invalid)?;
        let value = quick_xml::escape::unescape(std::str::from_utf8(&a.value).map_err(invalid)?)
            .map_err(invalid)?;
        if matches!(key, "fill-opacity" | "stroke-opacity" | "opacity")
            && is_unit_opacity(value.as_ref())
        {
            continue;
        }
        if is_svg && key == "version" && value.trim() == "1.1" {
            continue;
        }
        if matches!(key, "viewBox" | "points") {
            let normalized = normalize_number_list(value.as_ref());
            clean.push_attribute((key, normalized.as_str()));
        } else if key == "class" {
            let collapsed = collapse_ws(value.as_ref());
            if !collapsed.is_empty() {
                clean.push_attribute((key, collapsed.as_str()));
            }
        } else {
            clean.push_attribute((key, value.as_ref()));
        }
    }
    Ok(clean)
}

fn flush_pending_groups(
    writer: &mut Writer<Vec<u8>>,
    pending_g: &mut Vec<(usize, BytesStart<'static>)>,
) -> ToolResult<()> {
    for (_, group) in pending_g.drain(..) {
        writer.write_event(Event::Start(group)).map_err(invalid)?;
    }
    Ok(())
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
    let mut depth = 0usize;
    let mut preserve_until = None;
    let mut pending_g: Vec<(usize, BytesStart<'static>)> = Vec::new();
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
                let is_plain_group = preserve_until.is_none()
                    && name.as_ref() == b"g"
                    && node.attributes().next().is_none();
                if empty {
                    if is_plain_group {
                        continue;
                    }
                    flush_pending_groups(&mut writer, &mut pending_g)?;
                    Event::Empty(node)
                } else {
                    depth += 1;
                    if is_plain_group {
                        pending_g.push((depth, node));
                        continue;
                    }
                    flush_pending_groups(&mut writer, &mut pending_g)?;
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
                if pending_g.last().is_some_and(|&(d, _)| d == depth) {
                    pending_g.pop();
                    depth -= 1;
                    continue;
                }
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
            _ => {
                flush_pending_groups(&mut writer, &mut pending_g)?;
                event
            }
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
