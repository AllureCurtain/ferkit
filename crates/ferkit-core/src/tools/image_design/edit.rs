use super::design::{color, decode, edited, invalid, report};
use crate::{CancellationToken, ToolOptions, ToolOutput, ToolResult};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{imageops as ops, ImageEncoder, RgbaImage};
use ops::FilterType::Lanczos3;
use serde_json::json;

pub(super) fn crop(mut img: RgbaImage, o: &ToolOptions) -> ToolResult<ToolOutput> {
    let (w, h) = img.dimensions();
    let x = o.get_i64("x", 0) as u32;
    let y = o.get_i64("y", 0) as u32;
    if x >= w || y >= h {
        return Err(invalid("Crop origin is outside the image"));
    }
    let dimension = |key, max| match o.get_i64(key, 0) as u32 {
        0 => Ok(max),
        d if d <= max => Ok(d),
        _ => Err(invalid(format!("Crop {key} exceeds image bounds"))),
    };
    let width = dimension("width", w - x)?;
    let height = dimension("height", h - y)?;
    if (width, height) != (w, h) {
        img = ops::crop_imm(&img, x, y, width, height).to_image();
    }
    img = match o.get_str("rotate", "0") {
        "90" => ops::rotate90(&img),
        "180" => ops::rotate180(&img),
        "270" => ops::rotate270(&img),
        _ => img,
    };
    let flip = o.get_str("flip", "none");
    if matches!(flip, "horizontal" | "both") {
        ops::flip_horizontal_in_place(&mut img);
    }
    if matches!(flip, "vertical" | "both") {
        ops::flip_vertical_in_place(&mut img);
    }
    let target = o.get_i64("resize_width", 0) as u32;
    if target > 0 && target != img.width() {
        let height = (target as f64 * img.height() as f64 / img.width() as f64)
            .round()
            .max(1.) as u32;
        if height > 16384 || target > 16384 || target * height > 16 * 1024 * 1024 {
            return Err(invalid("Resize exceeds the pixel budget"));
        }
        img = ops::resize(&img, target, height, Lanczos3);
    }
    edited(
        &img,
        json!({"source_dimensions":[w,h],"region":[x,y,width,height]}),
    )
}

fn encode_png_optimal(img: &RgbaImage) -> ToolResult<(Vec<u8>, &'static str)> {
    let (w, h) = img.dimensions();
    let mut all_opaque = true;
    let mut all_gray = true;
    for p in img.pixels() {
        if p[3] != 255 {
            all_opaque = false;
        }
        if p[0] != p[1] || p[1] != p[2] {
            all_gray = false;
        }
        if !all_opaque && !all_gray {
            break;
        }
    }
    let mut data = Vec::new();
    let encoder =
        PngEncoder::new_with_quality(&mut data, CompressionType::Best, FilterType::Adaptive);
    let color_type = match (all_opaque, all_gray) {
        (true, true) => {
            let buf: Vec<u8> = img.pixels().map(|p| p[0]).collect();
            encoder
                .write_image(&buf, w, h, image::ExtendedColorType::L8)
                .map_err(invalid)?;
            "l8"
        }
        (false, true) => {
            let mut buf = Vec::with_capacity((w * h * 2) as usize);
            for p in img.pixels() {
                buf.push(p[0]);
                buf.push(p[3]);
            }
            encoder
                .write_image(&buf, w, h, image::ExtendedColorType::La8)
                .map_err(invalid)?;
            "la8"
        }
        (true, false) => {
            let mut buf = Vec::with_capacity((w * h * 3) as usize);
            for p in img.pixels() {
                buf.extend_from_slice(&p.0[..3]);
            }
            encoder
                .write_image(&buf, w, h, image::ExtendedColorType::Rgb8)
                .map_err(invalid)?;
            "rgb8"
        }
        (false, false) => {
            encoder
                .write_image(img, w, h, image::ExtendedColorType::Rgba8)
                .map_err(invalid)?;
            "rgba8"
        }
    };
    Ok((data, color_type))
}

fn png_quantize(img: &RgbaImage, quality: u8) -> RgbaImage {
    if quality >= 100 {
        return img.clone();
    }
    let t = f64::from(quality.saturating_sub(1)) / 98.0;
    let levels = (2.0_f64.powf(1.0 + t * 6.0)).round().clamp(2.0, 128.0) as u32;
    let alpha_levels = levels.max(4);
    let max_c = levels - 1;
    let max_a = alpha_levels - 1;
    let mut out = img.clone();
    for p in out.pixels_mut() {
        if p[3] == 0 {
            p.0 = [0, 0, 0, 0];
            continue;
        }
        for c in &mut p.0[..3] {
            let idx = (u32::from(*c) * max_c + 127) / 255;
            *c = ((idx * 255 + max_c / 2) / max_c) as u8;
        }
        if p[3] != 255 {
            let idx = (u32::from(p[3]) * max_a + 127) / 255;
            p[3] = ((idx * 255 + max_a / 2) / max_a) as u8;
        }
    }
    out
}

pub(super) fn compress(
    img: RgbaImage,
    original: usize,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let (w, h) = img.dimensions();
    let target = o.get_i64("target_bytes", 0) as usize;
    let format = o.get_str("format", "png");
    let quality = o.get_i64("quality", 85).clamp(1, 100) as u8;
    let (bytes, used, color_type) = match format {
        "png" => {
            let (lossless_bytes, lossless_ct) = encode_png_optimal(&img)?;
            let mut best = (lossless_bytes, None::<u8>, lossless_ct);
            if quality < 100 {
                cancel.check()?;
                let quantized = png_quantize(&img, quality);
                let (q_bytes, q_ct) = encode_png_optimal(&quantized)?;
                if q_bytes.len() < best.0.len() {
                    best = (q_bytes, Some(quality), q_ct);
                }
            }
            if target > 0 && best.0.len() > target {
                let mut lo = 1u8;
                let mut hi = quality.min(99);
                let mut best_fit: Option<(Vec<u8>, u8, &'static str)> = None;
                while lo <= hi {
                    cancel.check()?;
                    let mid = lo + (hi - lo) / 2;
                    let quantized = png_quantize(&img, mid);
                    let (data, ct) = encode_png_optimal(&quantized)?;
                    if data.len() < best.0.len() {
                        best = (data.clone(), Some(mid), ct);
                    }
                    if data.len() <= target {
                        best_fit = Some((data, mid, ct));
                        lo = mid + 1;
                    } else if mid == 1 {
                        break;
                    } else {
                        hi = mid - 1;
                    }
                }
                if let Some((data, q, ct)) = best_fit {
                    if best.0.len() > target
                        || data.len() <= best.0.len()
                        || q > best.1.unwrap_or(0)
                    {
                        best = (data, Some(q), ct);
                    }
                }
            }
            best
        }
        "jpeg" => {
            let mut rgb = Vec::with_capacity((w * h * 3) as usize);
            for p in img.pixels() {
                for &c in &p.0[..3] {
                    rgb.push((255 - ((255 - c) as u32 * p[3] as u32 + 127) / 255) as u8);
                }
            }
            let (data, used) = find_quality(quality, target, cancel, |q| {
                let mut data = Vec::new();
                JpegEncoder::new_with_quality(&mut data, q)
                    .encode(&rgb, w, h, image::ExtendedColorType::Rgb8)
                    .map_err(invalid)?;
                Ok(data)
            })?;
            (data, used, "rgb8")
        }
        "webp" => {
            let pixels = webp_rust::ImageBuffer {
                width: w as usize,
                height: h as usize,
                rgba: img.into_raw(),
            };
            let (data, used) = find_quality(quality, target, cancel, |q| {
                let config = webp_rust::LossyEncodingConfig {
                    quality: q as f32,
                    ..Default::default()
                };
                webp_rust::encode_lossy_with_config(&pixels, &config, None).map_err(invalid)
            })?;
            (data, used, "rgba8")
        }
        _ => return Err(invalid("Unsupported compression format")),
    };
    let data = json!({"format":format,"color_type":color_type,"width":w,"height":h,"original_bytes":original,"output_bytes":bytes.len(),"bytes_saved":original as i64-bytes.len() as i64,"quality":used,"target_bytes":target,"target_met":target==0||bytes.len()<=target});
    Ok(report(data)?.with_binary(bytes, format!("image/{format}")))
}

fn find_quality(
    max: u8,
    target: usize,
    cancel: &CancellationToken,
    encode: impl Fn(u8) -> ToolResult<Vec<u8>>,
) -> ToolResult<(Vec<u8>, Option<u8>)> {
    let mut best = encode(max)?;
    let mut quality = max;
    if target > 0 && best.len() > target {
        let (mut lo, mut hi) = (1, max - 1);
        while lo <= hi {
            cancel.check()?;
            let mid = (lo + hi) / 2;
            let data = encode(mid)?;
            let fits = data.len() <= target;
            if fits || data.len() < best.len() {
                best = data;
                quality = mid;
            }
            if fits {
                lo = mid + 1;
            } else {
                hi = mid - 1;
            }
        }
    }
    Ok((best, Some(quality)))
}

fn text_layer(text: &str, o: &ToolOptions) -> ToolResult<RgbaImage> {
    use ab_glyph::{point, Font, FontRef, OutlinedGlyph, ScaleFont};
    use std::collections::HashSet;
    use std::sync::OnceLock;
    static FONTS: OnceLock<fontdb::Database> = OnceLock::new();
    if text.trim().is_empty() || text.chars().count() > 512 {
        return Err(invalid("Watermark requires 1 to 512 characters"));
    }
    let db = FONTS.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        db
    });
    let size = o.get_i64("font_size", 24).clamp(1, 512) as f32;
    let ink = color(o.get_str("color", "#222222"))?;

    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    let mut push_face = |id: fontdb::ID| {
        if seen.insert(id) {
            candidates.push(id);
        }
    };

    let requested_family = o.get_str("font_family", "").trim();
    if !requested_family.is_empty() {
        if let Some(id) = db.query(&fontdb::Query {
            families: &[fontdb::Family::Name(requested_family)],
            ..Default::default()
        }) {
            push_face(id);
        }
    }
    if let Some(id) = db.query(&fontdb::Query {
        families: &[
            fontdb::Family::Name("Arial"),
            fontdb::Family::Name("DejaVu Sans"),
            fontdb::Family::SansSerif,
        ],
        ..Default::default()
    }) {
        push_face(id);
    }
    for cjk_family in [
        "PingFang SC",
        "Hiragino Sans GB",
        "Noto Sans CJK SC",
        "Microsoft YaHei",
        "WenQuanYi Micro Hei",
    ] {
        if let Some(id) = db.query(&fontdb::Query {
            families: &[fontdb::Family::Name(cjk_family)],
            ..Default::default()
        }) {
            push_face(id);
        }
    }
    for face in db.faces() {
        push_face(face.id);
    }

    let baseline = candidates
        .iter()
        .find_map(|&id| {
            db.with_face_data(id, |data, index| {
                let font = FontRef::try_from_slice_and_index(data, index).ok()?;
                Some(font.as_scaled(size).ascent())
            })
            .flatten()
        })
        .ok_or_else(|| {
            invalid("No installed font can render this watermark within the pixel limit")
        })?;

    let mut caret = point(0., baseline);
    let mut glyphs: Vec<OutlinedGlyph> = Vec::new();
    for ch in text.chars() {
        let mut rendered = false;
        for &id in &candidates {
            let hit = db
                .with_face_data(id, |data, index| {
                    let font = FontRef::try_from_slice_and_index(data, index).ok()?;
                    let scaled = font.as_scaled(size);
                    let gid = scaled.glyph_id(ch);
                    if gid.0 == 0 {
                        return None;
                    }
                    let advance = scaled.h_advance(gid);
                    let outlined = font.outline_glyph(gid.with_scale_and_position(size, caret));
                    Some((advance, outlined))
                })
                .flatten();
            if let Some((advance, outlined)) = hit {
                if let Some(g) = outlined {
                    glyphs.push(g);
                }
                caret.x += advance;
                rendered = true;
                break;
            }
        }
        if !rendered {
            if ch.is_whitespace() {
                caret.x += size * 0.35;
            } else {
                return Err(invalid(
                    "No installed font can render this watermark within the pixel limit",
                ));
            }
        }
    }

    if glyphs.is_empty() {
        return Err(invalid(
            "No installed font can render this watermark within the pixel limit",
        ));
    }

    let mut min = point(0., 0.);
    let mut max = point(caret.x, size);
    for g in &glyphs {
        let b = g.px_bounds();
        min.x = min.x.min(b.min.x);
        min.y = min.y.min(b.min.y);
        max.x = max.x.max(b.max.x);
        max.y = max.y.max(b.max.y);
    }
    let (w, h) = ((max.x - min.x).ceil() as u32, (max.y - min.y).ceil() as u32);
    if w == 0 || h == 0 || w > 16384 || h > 16384 || w * h > 16 * 1024 * 1024 {
        return Err(invalid(
            "No installed font can render this watermark within the pixel limit",
        ));
    }
    let mut canvas = RgbaImage::new(w, h);
    for glyph in glyphs {
        let origin = glyph.px_bounds().min - min;
        let ox = origin.x.floor().max(0.0) as u32;
        let oy = origin.y.floor().max(0.0) as u32;
        glyph.draw(|x, y, coverage| {
            let px = ox + x;
            let py = oy + y;
            if px < w && py < h {
                let alpha = (ink[3] as f32 * coverage).round() as u8;
                let dst = canvas.get_pixel_mut(px, py);
                if alpha > dst[3] {
                    let mut pixel = ink;
                    pixel[3] = alpha;
                    *dst = pixel;
                }
            }
        });
    }
    Ok(canvas)
}

pub(super) fn watermark(
    mut img: RgbaImage,
    raw: &[u8],
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let opacity = o.get_i64("opacity", 50).clamp(0, 100) as u32;
    if opacity == 0 {
        return edited(&img, json!({"opacity":0}));
    }
    let mut layer = if image::guess_format(raw).is_ok() {
        decode(raw)?
    } else {
        text_layer(std::str::from_utf8(raw).map_err(invalid)?, o)?
    };
    let (width, height) = img.dimensions();
    if layer.width() > width || layer.height() > height {
        layer = image::DynamicImage::ImageRgba8(layer)
            .resize(width, height, Lanczos3)
            .into_rgba8();
    }
    for p in layer.pixels_mut() {
        p[3] = ((u32::from(p[3]) * opacity + 50) / 100) as u8;
    }
    let position = o.get_str("position", "bottom-right");
    let margin = o.get_i64("margin", 8).clamp(0, 8192) as u32;
    if position == "tile" {
        for y in (0..height).step_by((layer.height() + margin) as usize) {
            cancel.check()?;
            for x in (0..width).step_by((layer.width() + margin) as usize) {
                ops::overlay(&mut img, &layer, x.into(), y.into());
            }
        }
    } else {
        let dx = width - layer.width();
        let dy = height - layer.height();
        let (x, y) = if position == "center" {
            (dx / 2, dy / 2)
        } else {
            let x = if position.ends_with("left") {
                margin.min(dx)
            } else {
                dx.saturating_sub(margin)
            };
            let y = if position.starts_with("top") {
                margin.min(dy)
            } else {
                dy.saturating_sub(margin)
            };
            (x, y)
        };
        ops::overlay(&mut img, &layer, x.into(), y.into());
    }
    edited(
        &img,
        json!({"opacity":opacity,"position":position,"mark_dimensions":layer.dimensions()}),
    )
}
