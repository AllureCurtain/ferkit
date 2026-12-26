//! Offline Image Metadata Inspector, EXIF Stripper, Converter & Resizer (`image-inspect`).

use std::io::Cursor;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use exif::{Context, In, Tag, Value as ExifValue};
use image::imageops::FilterType;
use image::ImageFormat;
use serde_json::{json, Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, PreviewKind, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};
use crate::tools::raster::{decode_image_bounded, load_image_input_bytes};

/// Inspects raster image metadata (format, dimensions, color type, aspect ratio, EXIF tags),
/// or strips metadata / converts format / resizes into a clean Data URI.
pub struct ImageInspectTool;

impl Tool for ImageInspectTool {
    fn id(&self) -> &'static str {
        "image-inspect"
    }

    fn name(&self) -> &'static str {
        "Image Inspector / Strip EXIF / Convert"
    }

    fn summary(&self) -> &'static str {
        "Inspect PNG/JPEG/WebP/GIF/BMP image metadata, strip EXIF/ancillary metadata, resize, inspect ICC profiles, or convert to AVIF and other formats"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Generator
    }

    fn accepts_binary_input(&self) -> bool {
        true
    }

    fn detect_bytes(&self, header: &[u8]) -> Confidence {
        let is_png = header.starts_with(b"\x89PNG\r\n\x1a\n");
        let is_jpeg = header.starts_with(&[0xff, 0xd8, 0xff]);
        let is_webp = header.len() >= 12 && &header[0..4] == b"RIFF" && &header[8..12] == b"WEBP";
        let is_gif = header.starts_with(b"GIF87a") || header.starts_with(b"GIF89a");
        let is_bmp =
            header.len() >= 14 && header.starts_with(b"BM") && header[6..10] == [0, 0, 0, 0];
        let is_avif = header.len() >= 12
            && &header[4..8] == b"ftyp"
            && header[8..header.len().min(32)]
                .windows(4)
                .any(|w| w == b"avif" || w == b"avis");
        if is_png || is_jpeg || is_webp || is_gif || is_bmp || is_avif {
            Confidence::new(0.92)
        } else {
            Confidence::NONE
        }
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["img-inspect", "exif-strip", "image-convert", "image-resize"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "image", "png", "jpeg", "webp", "gif", "exif", "metadata", "resize", "convert",
            "data-uri",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Inspect metadata only, or re-encode clean pixels (stripping EXIF/chunks) into a target format",
                vec![
                    "inspect",
                    "strip-to-png",
                    "strip-to-jpeg",
                    "strip-to-webp",
                    "strip-to-gif",
                    "strip-to-bmp",
                    #[cfg(feature = "avif")]
                    "strip-to-avif",
                ],
                "inspect",
            ),
            OptionSpec::int_opt(
                "max_width",
                "Max Width (0 = keep)",
                "Optional maximum width in pixels when converting/stripping (preserves aspect ratio)",
                0,
                Some(0),
                Some(8192),
            ),
            OptionSpec::int_opt(
                "max_height",
                "Max Height (0 = keep)",
                "Optional maximum height in pixels when converting/stripping (preserves aspect ratio)",
                0,
                Some(0),
                Some(8192),
            ),
        ]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        match options.get_str("mode", "inspect") {
            "inspect" => (None, Some("json")),
            _ => (None, None),
        }
    }

    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match options.get_str("mode", "inspect") {
            "strip-to-png" => "png",
            "strip-to-jpeg" => "jpg",
            "strip-to-webp" => "webp",
            "strip-to-gif" => "gif",
            "strip-to-bmp" => "bmp",
            "strip-to-avif" => "avif",
            _ => "json",
        }
    }

    fn preview_kind(&self, options: &ToolOptions) -> PreviewKind {
        if options.get_str("mode", "inspect") == "inspect" {
            PreviewKind::None
        } else {
            PreviewKind::Image
        }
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
        let mode = options.get_str("mode", "inspect");
        let max_w = options.get_i64("max_width", 0).max(0) as u32;
        let max_h = options.get_i64("max_height", 0).max(0) as u32;

        let raw_bytes = load_image_input_bytes(input)?;
        let detected_fmt = image::guess_format(&raw_bytes)
            .map_err(|e| ToolError::InvalidInput(format!("unrecognized image format: {e}")))?;
        let img = decode_image_bounded(&raw_bytes, Some(detected_fmt))?;

        let (w, h) = (img.width(), img.height());
        let color_type = format!("{:?}", img.color());
        let has_alpha = img.color().has_alpha();
        let gcd = gcd_u32(w, h).max(1);
        let aspect = format!("{}:{}", w / gcd, h / gcd);

        let parsed_exif = parse_exif(&raw_bytes);

        if mode == "inspect" {
            let has_exif = parsed_exif
                .as_ref()
                .is_some_and(|exif| exif.fields().next().is_some());
            let has_ancillary = detect_ancillary_metadata(&raw_bytes, detected_fmt);
            let exif_json = parsed_exif
                .as_ref()
                .filter(|exif| exif.fields().next().is_some())
                .map(summarize_exif)
                .unwrap_or(Value::Null);
            cancel.check()?;
            let icc = icc_summary(&raw_bytes, detected_fmt);
            let structured = json!({
                "has_icc":icc.is_some(),
                "icc":icc,
                "mode": "inspect",
                "format": format!("{detected_fmt:?}"),
                "mime_type": detected_fmt.to_mime_type(),
                "width": w,
                "height": h,
                "pixels": u64::from(w) * u64::from(h),
                "aspect_ratio": aspect,
                "color_type": color_type,
                "has_alpha": has_alpha,
                "bytes": raw_bytes.len(),
                "metadata_detected": has_exif || has_ancillary || icc.is_some(),
                "has_exif": has_exif,
                "exif": exif_json,
            });
            let text = serde_json::to_string_pretty(&structured)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            return Ok(ToolOutput::with_structured(text, structured));
        }

        let target_fmt = match mode {
            "strip-to-png" => ImageFormat::Png,
            "strip-to-jpeg" => ImageFormat::Jpeg,
            "strip-to-webp" => ImageFormat::WebP,
            "strip-to-gif" => ImageFormat::Gif,
            "strip-to-bmp" => ImageFormat::Bmp,
            #[cfg(feature = "avif")]
            "strip-to-avif" => ImageFormat::Avif,
            #[cfg(not(feature = "avif"))]
            "strip-to-avif" => {
                return Err(ToolError::InvalidOption {
                    key: "mode".to_owned(),
                    reason: "AVIF export requires the `avif` Cargo feature".to_owned(),
                });
            }
            other => {
                return Err(ToolError::InvalidOption {
                    key: "mode".to_owned(),
                    reason: format!("unsupported mode `{other}`"),
                });
            }
        };

        cancel.check()?;
        // Bake EXIF Orientation into pixels before re-encoding strips the EXIF tag,
        // so portrait smartphone photos stay upright after metadata removal.
        let orientation = parsed_exif
            .as_ref()
            .and_then(|ex| find_exif_field(ex, Tag::Orientation))
            .and_then(|f| f.value.get_uint(0))
            .unwrap_or(1);
        let oriented = apply_exif_orientation(img, orientation);
        let (ow, oh) = (oriented.width(), oriented.height());

        let processed = if max_w > 0 || max_h > 0 {
            let bound_w = if max_w > 0 { max_w } else { u32::MAX };
            let bound_h = if max_h > 0 { max_h } else { u32::MAX };
            if ow > bound_w || oh > bound_h {
                oriented.resize(bound_w, bound_h, FilterType::Lanczos3)
            } else {
                oriented
            }
        } else {
            oriented
        };

        // Re-encoding fresh pixel buffers drops all EXIF / XMP / IPTC / PNG text chunks.
        let mut out_buf = Cursor::new(Vec::new());
        if target_fmt == ImageFormat::Jpeg {
            let rgb = processed.to_rgb8();
            rgb.write_to(&mut out_buf, ImageFormat::Jpeg)
                .map_err(|e| ToolError::Execution(format!("JPEG encode failed: {e}")))?;
        } else {
            processed
                .write_to(&mut out_buf, target_fmt)
                .map_err(|e| ToolError::Execution(format!("{target_fmt:?} encode failed: {e}")))?;
        }

        let out_bytes = out_buf.into_inner();
        let mime = target_fmt.to_mime_type();
        let data_uri = format!("data:{mime};base64,{}", STANDARD.encode(&out_bytes));
        let savings_bytes = raw_bytes.len() as i64 - out_bytes.len() as i64;

        let structured = json!({
            "mode": mode,
            "source_format": format!("{detected_fmt:?}"),
            "target_format": format!("{target_fmt:?}"),
            "mime_type": mime,
            "original_dimensions": [w, h],
            "output_dimensions": [processed.width(), processed.height()],
            "original_bytes": raw_bytes.len(),
            "output_bytes": out_bytes.len(),
            "bytes_saved": savings_bytes,
            "exif_stripped": true,
            "orientation_applied": orientation,
            "data_uri": data_uri,
        });

        Ok(ToolOutput::with_structured(data_uri, structured).with_binary(out_bytes, mime))
    }
}

/// Applies the EXIF Orientation tag (TIFF 1..=8) directly to pixel data.
fn apply_exif_orientation(img: image::DynamicImage, orientation: u32) -> image::DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

fn gcd_u32(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

fn parse_exif(bytes: &[u8]) -> Option<exif::Exif> {
    let mut cursor = Cursor::new(bytes);
    let mut reader = exif::Reader::new();
    reader.continue_on_error(true);
    match reader.read_from_container(&mut cursor) {
        Ok(exif) => Some(exif),
        Err(err) => err.distill_partial_result(|_| {}).ok(),
    }
}

fn summarize_exif(exif: &exif::Exif) -> Value {
    let mut obj = Map::new();

    if let Some(v) = exif_ascii(exif, Tag::Make) {
        obj.insert("make".into(), Value::String(v));
    }
    if let Some(v) = exif_ascii(exif, Tag::Model) {
        obj.insert("model".into(), Value::String(v));
    }
    if let Some(v) = exif_ascii(exif, Tag::Software) {
        obj.insert("software".into(), Value::String(v));
    }
    if let Some(v) = exif_ascii(exif, Tag::Artist) {
        obj.insert("artist".into(), Value::String(v));
    }
    if let Some(v) = exif_ascii(exif, Tag::LensModel) {
        obj.insert("lens_model".into(), Value::String(v));
    }
    if let Some(v) = exif_datetime(exif, Tag::DateTimeOriginal) {
        obj.insert("datetime_original".into(), Value::String(v));
    }
    if let Some(v) = exif_datetime(exif, Tag::DateTimeDigitized) {
        obj.insert("datetime_digitized".into(), Value::String(v));
    }
    if let Some(v) = exif_datetime(exif, Tag::DateTime) {
        obj.insert("datetime".into(), Value::String(v));
    }

    if let Some(orientation) = find_exif_field(exif, Tag::Orientation).and_then(|f| {
        f.value
            .get_uint(0)
            .map(|n| (n, orientation_name(n).to_owned()))
    }) {
        let (n, name) = orientation;
        obj.insert("orientation".into(), json!(n));
        obj.insert("orientation_name".into(), Value::String(name));
    }

    if let Some(field) = find_exif_field(exif, Tag::ExposureTime) {
        let display_field = canonical_field(field);
        let display = display_field
            .display_value()
            .with_unit(exif)
            .to_string()
            .trim()
            .to_owned();
        if !display.is_empty() {
            obj.insert("exposure_time".into(), Value::String(display));
        }
        if let Some(seconds) = exif_value_f64(&field.value) {
            if seconds.is_finite() && seconds >= 0.0 {
                obj.insert("exposure_time_seconds".into(), json!(seconds));
            }
        }
    }
    if let Some(f_number) = exif_field_f64(exif, Tag::FNumber) {
        obj.insert("f_number".into(), json!(f_number));
    }
    if let Some(iso) = exif_field_uint(exif, Tag::PhotographicSensitivity) {
        obj.insert("iso".into(), json!(iso));
    }
    if let Some(focal) = exif_field_f64(exif, Tag::FocalLength) {
        obj.insert("focal_length".into(), json!(focal));
    }
    if let Some(focal_35) = exif_field_uint(exif, Tag::FocalLengthIn35mmFilm) {
        obj.insert("focal_length_35mm".into(), json!(focal_35));
    }

    if let Some(lat) = gps_coordinate(exif, Tag::GPSLatitude, Tag::GPSLatitudeRef) {
        obj.insert("gps_latitude".into(), json!(lat));
    }
    if let Some(lon) = gps_coordinate(exif, Tag::GPSLongitude, Tag::GPSLongitudeRef) {
        obj.insert("gps_longitude".into(), json!(lon));
    }
    if let Some(alt) = gps_altitude(exif) {
        obj.insert("gps_altitude".into(), json!(alt));
    }

    let mut tags = Map::new();
    for field in exif.fields() {
        let display_field = canonical_field(field);
        let name = display_field.tag.to_string();
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let rendered = display_field.display_value().with_unit(exif).to_string();
        tags.entry(name.to_owned())
            .or_insert_with(|| Value::String(rendered));
    }
    obj.insert("tags".into(), Value::Object(tags));

    Value::Object(obj)
}

fn find_exif_field(exif: &exif::Exif, tag: Tag) -> Option<&exif::Field> {
    if let Some(field) = exif.get_field(tag, In::PRIMARY) {
        return Some(field);
    }
    // Some writers (notably Pillow) store Exif IFD tags directly in IFD0
    // using the TIFF tag context instead of an Exif sub-IFD.
    if tag.context() == Context::Exif {
        return exif.get_field(Tag(Context::Tiff, tag.number()), In::PRIMARY);
    }
    None
}

fn canonical_tag(tag: Tag) -> Tag {
    if tag.context() != Context::Tiff {
        return tag;
    }
    match tag.number() {
        0x829a => Tag::ExposureTime,
        0x829d => Tag::FNumber,
        0x8822 => Tag::ExposureProgram,
        0x8827 => Tag::PhotographicSensitivity,
        0x9000 => Tag::ExifVersion,
        0x9003 => Tag::DateTimeOriginal,
        0x9004 => Tag::DateTimeDigitized,
        0x9201 => Tag::ShutterSpeedValue,
        0x9202 => Tag::ApertureValue,
        0x9203 => Tag::BrightnessValue,
        0x9204 => Tag::ExposureBiasValue,
        0x9205 => Tag::MaxApertureValue,
        0x9206 => Tag::SubjectDistance,
        0x9207 => Tag::MeteringMode,
        0x9208 => Tag::LightSource,
        0x9209 => Tag::Flash,
        0x920a => Tag::FocalLength,
        0x927c => Tag::MakerNote,
        0x9286 => Tag::UserComment,
        0xa434 => Tag::LensModel,
        _ => tag,
    }
}

fn canonical_field(field: &exif::Field) -> exif::Field {
    let tag = canonical_tag(field.tag);
    if tag == field.tag {
        field.clone()
    } else {
        exif::Field {
            tag,
            ifd_num: field.ifd_num,
            value: field.value.clone(),
        }
    }
}

fn exif_ascii(exif: &exif::Exif, tag: Tag) -> Option<String> {
    let field = find_exif_field(exif, tag)?;
    match &field.value {
        ExifValue::Ascii(values) => {
            let raw = values.first()?;
            let text = String::from_utf8_lossy(raw);
            let trimmed = text.trim_matches(|c: char| c == '\0' || c.is_whitespace());
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        }
        _ => {
            let text = field.display_value().to_string();
            let trimmed = text.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        }
    }
}

fn exif_datetime(exif: &exif::Exif, tag: Tag) -> Option<String> {
    let field = find_exif_field(exif, tag)?;
    let ExifValue::Ascii(values) = &field.value else {
        return None;
    };
    let raw = values.first()?;
    match exif::DateTime::from_ascii(raw) {
        Ok(dt) => Some(dt.to_string()),
        Err(_) => {
            let text = String::from_utf8_lossy(raw);
            let trimmed = text.trim_matches(|c: char| c == '\0' || c.is_whitespace());
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        }
    }
}

fn exif_field_uint(exif: &exif::Exif, tag: Tag) -> Option<u32> {
    find_exif_field(exif, tag)?.value.get_uint(0)
}

fn exif_field_f64(exif: &exif::Exif, tag: Tag) -> Option<f64> {
    let value = &find_exif_field(exif, tag)?.value;
    let number = exif_value_f64(value)?;
    number.is_finite().then_some(number)
}

fn exif_value_f64(value: &ExifValue) -> Option<f64> {
    match value {
        ExifValue::Rational(v) => v
            .first()
            .filter(|r| r.denom != 0)
            .map(exif::Rational::to_f64),
        ExifValue::SRational(v) => v
            .first()
            .filter(|r| r.denom != 0)
            .map(exif::SRational::to_f64),
        ExifValue::Short(v) => v.first().map(|&n| f64::from(n)),
        ExifValue::Long(v) => v.first().map(|&n| f64::from(n)),
        ExifValue::SShort(v) => v.first().map(|&n| f64::from(n)),
        ExifValue::SLong(v) => v.first().map(|&n| f64::from(n)),
        ExifValue::Byte(v) => v.first().map(|&n| f64::from(n)),
        ExifValue::SByte(v) => v.first().map(|&n| f64::from(n)),
        ExifValue::Float(v) => v.first().map(|&n| f64::from(n)),
        ExifValue::Double(v) => v.first().copied(),
        _ => None,
    }
}

fn gps_coordinate(exif: &exif::Exif, coord_tag: Tag, ref_tag: Tag) -> Option<f64> {
    let field = find_exif_field(exif, coord_tag)?;
    let ExifValue::Rational(parts) = &field.value else {
        return None;
    };
    if parts.len() < 3 || parts.iter().any(|r| r.denom == 0) {
        return None;
    }
    let degrees = parts[0].to_f64() + parts[1].to_f64() / 60.0 + parts[2].to_f64() / 3600.0;
    if !degrees.is_finite() {
        return None;
    }
    let negative = exif_ascii(exif, ref_tag).is_some_and(|r| {
        r.chars()
            .next()
            .is_some_and(|c| c.eq_ignore_ascii_case(&'S') || c.eq_ignore_ascii_case(&'W'))
    });
    Some(if negative { -degrees } else { degrees })
}

fn gps_altitude(exif: &exif::Exif) -> Option<f64> {
    let altitude = exif_field_f64(exif, Tag::GPSAltitude)?;
    let below_sea_level = exif_field_uint(exif, Tag::GPSAltitudeRef) == Some(1);
    Some(if below_sea_level {
        -altitude.abs()
    } else {
        altitude
    })
}

fn orientation_name(value: u32) -> &'static str {
    match value {
        1 => "Horizontal (normal)",
        2 => "Mirror horizontal",
        3 => "Rotate 180",
        4 => "Mirror vertical",
        5 => "Mirror horizontal and rotate 270 CW",
        6 => "Rotate 90 CW",
        7 => "Mirror horizontal and rotate 90 CW",
        8 => "Rotate 270 CW",
        _ => "Unknown",
    }
}

fn detect_ancillary_metadata(bytes: &[u8], fmt: ImageFormat) -> bool {
    match fmt {
        ImageFormat::Jpeg => jpeg_has_ancillary_metadata(bytes),
        ImageFormat::Png => png_has_ancillary_metadata(bytes),
        ImageFormat::WebP => webp_has_ancillary_metadata(bytes),
        _ => false,
    }
}

fn jpeg_has_ancillary_metadata(bytes: &[u8]) -> bool {
    if bytes.len() < 4 || bytes[0] != 0xff || bytes[1] != 0xd8 {
        return false;
    }
    let mut pos = 2usize;
    while pos + 1 < bytes.len() {
        if bytes[pos] != 0xff {
            break;
        }
        while pos < bytes.len() && bytes[pos] == 0xff {
            pos += 1;
        }
        let Some(&marker) = bytes.get(pos) else {
            break;
        };
        pos += 1;
        // End of image or start of scan: stop before entropy-coded pixel data.
        if marker == 0xd9 || marker == 0xda {
            break;
        }
        // Standalone markers without a length field.
        if marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            continue;
        }
        let Some(len_bytes) = bytes.get(pos..pos + 2) else {
            break;
        };
        let seg_len = usize::from(u16::from_be_bytes([len_bytes[0], len_bytes[1]]));
        if seg_len < 2 {
            break;
        }
        let Some(seg_end) = pos.checked_add(seg_len) else {
            break;
        };
        let data_end = seg_end.min(bytes.len());
        let data = bytes.get(pos + 2..data_end).unwrap_or(&[]);
        match marker {
            0xe1 => {
                // APP1: Exif or XMP.
                if data.starts_with(b"Exif\0\0")
                    || data.starts_with(b"http://ns.adobe.com/xap/1.0/\0")
                {
                    return true;
                }
            }
            // APP2 (ICC profile), APP13 (IPTC/Photoshop), COM comment.
            0xe2 | 0xed | 0xfe if !data.is_empty() => return true,
            _ => {}
        }
        if seg_end > bytes.len() {
            break;
        }
        pos = seg_end;
    }
    false
}

fn png_has_ancillary_metadata(bytes: &[u8]) -> bool {
    const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if !bytes.starts_with(&PNG_SIG) {
        return false;
    }
    let mut pos = 8usize;
    while pos + 8 <= bytes.len() {
        let Some(len_bytes) = bytes.get(pos..pos + 4) else {
            break;
        };
        let chunk_len =
            u32::from_be_bytes([len_bytes[0], len_bytes[1], len_bytes[2], len_bytes[3]]) as usize;
        let Some(chunk_type) = bytes.get(pos + 4..pos + 8) else {
            break;
        };
        if chunk_type == b"eXIf"
            || chunk_type == b"tEXt"
            || chunk_type == b"iTXt"
            || chunk_type == b"zTXt"
        {
            return true;
        }
        if chunk_type == b"IEND" {
            break;
        }
        let Some(next) = pos.checked_add(12).and_then(|p| p.checked_add(chunk_len)) else {
            break;
        };
        if next > bytes.len() {
            break;
        }
        pos = next;
    }
    false
}

fn webp_has_ancillary_metadata(bytes: &[u8]) -> bool {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return false;
    }
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let fourcc = &bytes[pos..pos + 4];
        let Some(size_bytes) = bytes.get(pos + 4..pos + 8) else {
            break;
        };
        let chunk_size =
            u32::from_le_bytes([size_bytes[0], size_bytes[1], size_bytes[2], size_bytes[3]])
                as usize;
        if fourcc == b"EXIF" || fourcc == b"XMP " {
            return true;
        }
        let padded = chunk_size.saturating_add(chunk_size & 1);
        let Some(next) = pos.checked_add(8).and_then(|p| p.checked_add(padded)) else {
            break;
        };
        if next > bytes.len() {
            break;
        }
        pos = next;
    }
    false
}

fn icc_summary(bytes: &[u8], format: ImageFormat) -> Option<Value> {
    use image::ImageDecoder;
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let profile = reader.into_decoder().ok()?.icc_profile().ok()??;
    let field = |offset: usize| {
        profile
            .get(offset..offset + 4)
            .map(|v| String::from_utf8_lossy(v).trim().to_owned())
    };
    Some(
        json!({"bytes":profile.len(),"valid_header":profile.len()>=128 && &profile[36..40]==b"acsp",
        "version":profile.get(8..10).map(|v|format!("{}.{}.{}",v[0],v[1]>>4,v[1]&15)),
        "class":field(12),"color_space":field(16),"connection_space":field(20),"creator":field(80)}),
    )
}
