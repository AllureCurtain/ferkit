use super::*;
use image::codecs::{
    jpeg::JpegEncoder,
    png::{CompressionType, FilterType, PngEncoder},
};
use image::{imageops as ops, ImageEncoder};
use ops::FilterType::Lanczos3;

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
    let (bytes, used) = match format {
        "png" => {
            let mut data = Vec::new();
            PngEncoder::new_with_quality(&mut data, CompressionType::Best, FilterType::Adaptive)
                .write_image(&img, w, h, image::ExtendedColorType::Rgba8)
                .map_err(invalid)?;
            (data, None)
        }
        "jpeg" => {
            let mut rgb = Vec::with_capacity((w * h * 3) as usize);
            for p in img.pixels() {
                for &c in &p.0[..3] {
                    rgb.push((255 - ((255 - c) as u32 * p[3] as u32 + 127) / 255) as u8);
                }
            }
            find_quality(quality, target, cancel, |q| {
                let mut data = Vec::new();
                JpegEncoder::new_with_quality(&mut data, q)
                    .encode(&rgb, w, h, image::ExtendedColorType::Rgb8)
                    .map_err(invalid)?;
                Ok(data)
            })?
        }
        "webp" => {
            let pixels = webp_rust::ImageBuffer {
                width: w as usize,
                height: h as usize,
                rgba: img.into_raw(),
            };
            find_quality(quality, target, cancel, |q| {
                let config = webp_rust::LossyEncodingConfig {
                    quality: q as f32,
                    ..Default::default()
                };
                webp_rust::encode_lossy_with_config(&pixels, &config, None).map_err(invalid)
            })?
        }
        _ => return Err(invalid("Unsupported compression format")),
    };
    let data = json!({"format":format,"width":w,"height":h,"original_bytes":original,"output_bytes":bytes.len(),"bytes_saved":original as i64-bytes.len() as i64,"quality":used,"target_bytes":target,"target_met":target==0||bytes.len()<=target});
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
    use ab_glyph::{point, Font, FontRef, ScaleFont};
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
    let preferred = db.query(&fontdb::Query {
        families: &[
            fontdb::Family::Name("Arial"),
            fontdb::Family::Name("DejaVu Sans"),
            fontdb::Family::SansSerif,
        ],
        ..Default::default()
    });
    for id in preferred.into_iter().chain(db.faces().map(|f| f.id)) {
        let layer = db
            .with_face_data(id, |data, index| {
                let font = FontRef::try_from_slice_and_index(data, index).ok()?;
                let scaled = font.as_scaled(size);
                let mut caret = point(0., scaled.ascent());
                let mut glyphs = Vec::new();
                for ch in text.chars() {
                    let id = scaled.glyph_id(ch);
                    if id.0 == 0 {
                        return None;
                    }
                    if let Some(g) = font.outline_glyph(id.with_scale_and_position(size, caret)) {
                        glyphs.push(g);
                    }
                    caret.x += scaled.h_advance(id);
                }
                if glyphs.is_empty() {
                    return None;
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
                if w > 16384 || h > 16384 || w * h > 16 * 1024 * 1024 {
                    return None;
                }
                let mut canvas = RgbaImage::new(w, h);
                for glyph in glyphs {
                    let origin = glyph.px_bounds().min - min;
                    glyph.draw(|x, y, coverage| {
                        let mut pixel = ink;
                        pixel[3] = (ink[3] as f32 * coverage).round() as u8;
                        canvas.put_pixel(origin.x as u32 + x, origin.y as u32 + y, pixel);
                    });
                }
                Some(canvas)
            })
            .flatten();
        if let Some(layer) = layer {
            return Ok(layer);
        }
    }
    Err(invalid(
        "No installed font can render this watermark within the pixel limit",
    ))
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
