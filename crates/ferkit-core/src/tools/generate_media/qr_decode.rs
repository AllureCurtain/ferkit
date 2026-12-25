//! Offline QR Code Image Decoder (`qr-decode`).
//! Accepts a local image file (`ToolInput::File`), raw image bytes, or Base64 / Data URI image text.

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};
use crate::tools::raster::{decode_image_bounded, load_image_input_bytes};

/// Decodes one or more QR codes from a PNG/JPEG/WebP/GIF/BMP image file or Base64/Data URI.
pub struct QrDecodeTool;

impl Tool for QrDecodeTool {
    fn id(&self) -> &'static str {
        "qr-decode"
    }

    fn name(&self) -> &'static str {
        "QR Code Image Decoder"
    }

    fn summary(&self) -> &'static str {
        "Decode QR codes offline from a PNG/JPEG/WebP image file, Base64/Data URI, SVG QR, or Unicode QR art"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Generator
    }

    fn accepts_binary_input(&self) -> bool {
        true
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["qr-read", "qr-scan", "read-qr"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["qr", "qrcode", "decode", "scan", "image", "png", "jpeg"]
    }

    fn inverse_tool_id(&self) -> Option<&'static str> {
        Some("qr-generate")
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "output",
            "Output Format",
            "Emit decoded QR text payload or full JSON metadata",
            vec!["text", "json"],
            "text",
        )]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            crate::tools::samples::SAMPLE_QR_PNG_DATA_URI,
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let output_fmt = options.get_str("output", "text");
        let candidates = resolve_qr_grayscale_candidates(input)?;

        cancel.check()?;
        let mut decoded_items = Vec::new();
        let mut payloads = Vec::new();
        let mut dims = (0usize, 0usize);
        let mut saw_any_grid = false;

        for gray in candidates {
            cancel.check()?;
            let (w, h) = (gray.width() as usize, gray.height() as usize);
            dims = (w, h);
            let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| {
                gray.get_pixel(x as u32, y as u32)[0]
            });
            let grids = prepared.detect_grids();
            if grids.is_empty() {
                continue;
            }
            saw_any_grid = true;
            for grid in grids {
                cancel.check()?;
                if let Ok((meta, content)) = grid.decode() {
                    payloads.push(content.clone());
                    decoded_items.push(json!({
                        "content": content,
                        "version": meta.version.0,
                        "ecc_level": meta.ecc_level,
                        "mask": meta.mask,
                    }));
                }
            }
            if !decoded_items.is_empty() {
                break;
            }
        }

        if decoded_items.is_empty() {
            return Err(ToolError::InvalidInput(if saw_any_grid {
                "QR finder pattern detected, but payload could not be decoded".to_owned()
            } else {
                "no QR code detected in image".to_owned()
            }));
        }

        let (w, h) = dims;
        let structured = json!({
            "image_width": w,
            "image_height": h,
            "count": decoded_items.len(),
            "codes": decoded_items,
        });

        let text = match output_fmt {
            "json" => serde_json::to_string_pretty(&structured)
                .map_err(|e| ToolError::Execution(e.to_string()))?,
            "text" => payloads.join("\n---\n"),
            other => {
                return Err(ToolError::InvalidOption {
                    key: "output".to_owned(),
                    reason: format!("unsupported output `{other}`"),
                });
            }
        };

        Ok(ToolOutput::with_structured(text, structured))
    }
}

fn resolve_qr_grayscale_candidates(input: &ToolInput) -> ToolResult<Vec<image::GrayImage>> {
    if !matches!(input, ToolInput::File(_) | ToolInput::Bytes(_)) {
        if let Ok(text) = input.try_to_text() {
            if let Some(pair) = try_rasterize_unicode_qr(&text) {
                return Ok(pair);
            }
            if let Some(svg_img) = try_rasterize_svg_qr(&text) {
                return Ok(vec![svg_img]);
            }
        }
    }
    let img_bytes = load_image_input_bytes(input)?;
    let dyn_img = decode_image_bounded(&img_bytes, None)?;
    if dyn_img.color().has_alpha() {
        let mut rgba = dyn_img.into_rgba8();
        for p in rgba.pixels_mut() {
            let alpha = u32::from(p[3]);
            for v in &mut p.0[..3] {
                *v = (255 - ((255 - u32::from(*v)) * alpha + 127) / 255) as u8;
            }
        }
        return Ok(vec![image::DynamicImage::ImageRgba8(rgba).into_luma8()]);
    }
    Ok(vec![dyn_img.into_luma8()])
}

/// Rasterizes Unicode half-block QR art (`█`, `▀`, `▄`, ` `) as emitted by `qr-generate`
/// (`render=unicode`) into grayscale images (normal polarity + inverted fallback).
fn try_rasterize_unicode_qr(raw: &str) -> Option<Vec<image::GrayImage>> {
    let mut has_block = false;
    for ch in raw.chars() {
        match ch {
            '█' | '▀' | '▄' => has_block = true,
            ' ' | '\u{00A0}' | '\n' | '\r' => {}
            _ => return None,
        }
    }
    if !has_block {
        return None;
    }

    let lines: Vec<Vec<char>> = raw
        .lines()
        .map(|l| l.trim_end_matches('\r').chars().collect())
        .collect();
    let cols = lines.iter().map(Vec::len).max().unwrap_or(0);
    let rows = lines.len().saturating_mul(2);
    if cols < 10 || rows < 10 || cols > 512 || rows > 512 {
        return None;
    }

    let render_grid = |invert: bool| -> image::GrayImage {
        let quiet = 4usize;
        let scale = 6usize;
        let w = ((cols + quiet * 2) * scale) as u32;
        let h = ((rows + quiet * 2) * scale) as u32;
        let mut img = image::GrayImage::from_pixel(w, h, image::Luma([255u8]));
        for (r, line) in lines.iter().enumerate() {
            for (c, &ch) in line.iter().enumerate() {
                let (top_dark, bot_dark) = match ch {
                    '█' => (true, true),
                    '▀' => (true, false),
                    '▄' => (false, true),
                    _ => (false, false),
                };
                for (dy_mod, dark) in [(0usize, top_dark ^ invert), (1usize, bot_dark ^ invert)] {
                    if dark {
                        let px0 = ((c + quiet) * scale) as u32;
                        let py0 = ((r * 2 + dy_mod + quiet) * scale) as u32;
                        for dy in 0..scale as u32 {
                            for dx in 0..scale as u32 {
                                img.put_pixel(px0 + dx, py0 + dy, image::Luma([0u8]));
                            }
                        }
                    }
                }
            }
        }
        img
    };

    Some(vec![render_grid(false), render_grid(true)])
}

/// Rasterizes simple rectangular QR SVG output (such as `qr-generate -o render=svg`) into a
/// grayscale image by painting dark `<path d="M x y h w v h ...">` and `<rect>` modules.
fn try_rasterize_svg_qr(raw: &str) -> Option<image::GrayImage> {
    let trimmed = raw.trim();
    if !trimmed.contains("<svg") {
        return None;
    }

    let (vw, vh) = extract_svg_dimensions(trimmed)?;
    if vw < 16 || vh < 16 || vw > 4096 || vh > 4096 {
        return None;
    }

    let mut img = image::GrayImage::from_pixel(vw, vh, image::Luma([255u8]));
    let mut painted = 0usize;

    let mut cursor = trimmed;
    while let Some(pos) = cursor.find("<path") {
        let rest = &cursor[pos..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..=end];
        cursor = &rest[end + 1..];

        if is_light_fill(tag) {
            continue;
        }
        if let Some(d_val) = extract_xml_attr(tag, "d") {
            painted += paint_svg_qr_path(&mut img, d_val);
        }
    }

    let mut rcursor = trimmed;
    while let Some(pos) = rcursor.find("<rect") {
        let rest = &rcursor[pos..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..=end];
        rcursor = &rest[end + 1..];

        if is_light_fill(tag) {
            continue;
        }
        let x = extract_xml_attr(tag, "x")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
            .round() as i32;
        let y = extract_xml_attr(tag, "y")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
            .round() as i32;
        let w = extract_xml_attr(tag, "width")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
            .round() as i32;
        let h = extract_xml_attr(tag, "height")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
            .round() as i32;
        if w > 0 && h > 0 && !(x == 0 && y == 0 && w as u32 == vw && h as u32 == vh) {
            painted += fill_rect(&mut img, x, y, w, h);
        }
    }

    (painted > 0).then_some(img)
}

fn extract_svg_dimensions(svg: &str) -> Option<(u32, u32)> {
    let start = svg.find("<svg")?;
    let end = svg[start..].find('>')? + start;
    let tag = &svg[start..=end];
    if let Some(vb) = extract_xml_attr(tag, "viewBox") {
        let nums: Vec<f64> = vb
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f64>().ok())
            .collect();
        if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
            return Some((nums[2].round() as u32, nums[3].round() as u32));
        }
    }
    let w = extract_xml_attr(tag, "width")?
        .trim_end_matches("px")
        .parse::<f64>()
        .ok()?
        .round() as u32;
    let h = extract_xml_attr(tag, "height")?
        .trim_end_matches("px")
        .parse::<f64>()
        .ok()?
        .round() as u32;
    Some((w, h))
}

fn extract_xml_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let pattern = format!("{name}=");
    let mut search = tag;
    while let Some(idx) = search.find(&pattern) {
        let prev_ok = idx == 0
            || search.as_bytes()[idx - 1].is_ascii_whitespace()
            || search.as_bytes()[idx - 1] == b'<';
        let after = &search[idx + pattern.len()..];
        if prev_ok {
            let quote = after.as_bytes().first().copied()?;
            if quote == b'"' || quote == b'\'' {
                let inner = &after[1..];
                let end = inner.find(quote as char)?;
                return Some(&inner[..end]);
            }
        }
        search = after;
    }
    None
}

fn is_light_fill(tag: &str) -> bool {
    let Some(fill) = extract_xml_attr(tag, "fill") else {
        return false;
    };
    let lower = fill.trim().to_ascii_lowercase();
    matches!(lower.as_str(), "#fff" | "#ffffff" | "white" | "none")
}

fn paint_svg_qr_path(img: &mut image::GrayImage, d: &str) -> usize {
    let bytes = d.as_bytes();
    let mut i = 0usize;
    let mut painted = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'M' {
            i += 1;
            let Some(x) = parse_svg_int(bytes, &mut i) else {
                continue;
            };
            let Some(y) = parse_svg_int(bytes, &mut i) else {
                continue;
            };
            skip_svg_sep(bytes, &mut i);
            if i < bytes.len() && bytes[i] == b'h' {
                i += 1;
                if let Some(w) = parse_svg_int(bytes, &mut i) {
                    skip_svg_sep(bytes, &mut i);
                    if i < bytes.len() && bytes[i] == b'v' {
                        i += 1;
                        if let Some(h) = parse_svg_int(bytes, &mut i) {
                            painted += fill_rect(img, x, y, w, h);
                        }
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    painted
}

fn skip_svg_sep(bytes: &[u8], i: &mut usize) {
    while *i < bytes.len() && (bytes[*i].is_ascii_whitespace() || bytes[*i] == b',') {
        *i += 1;
    }
}

fn parse_svg_int(bytes: &[u8], i: &mut usize) -> Option<i32> {
    skip_svg_sep(bytes, i);
    let start = *i;
    if *i < bytes.len() && (bytes[*i] == b'-' || bytes[*i] == b'+') {
        *i += 1;
    }
    let digits_start = *i;
    while *i < bytes.len() && bytes[*i].is_ascii_digit() {
        *i += 1;
    }
    if *i == digits_start {
        return None;
    }
    std::str::from_utf8(&bytes[start..*i]).ok()?.parse().ok()
}

fn fill_rect(img: &mut image::GrayImage, x: i32, y: i32, w: i32, h: i32) -> usize {
    let (x0, x1) = if w >= 0 { (x, x + w) } else { (x + w, x) };
    let (y0, y1) = if h >= 0 { (y, y + h) } else { (y + h, y) };
    let max_x = img.width() as i32;
    let max_y = img.height() as i32;
    let mut count = 0usize;
    for py in y0.max(0)..y1.min(max_y) {
        for px in x0.max(0)..x1.min(max_x) {
            img.put_pixel(px as u32, py as u32, image::Luma([0u8]));
            count += 1;
        }
    }
    count
}
