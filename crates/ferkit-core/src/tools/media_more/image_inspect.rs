//! Offline Image Metadata Inspector, EXIF Stripper, Converter & Resizer (`image-inspect`).

use std::io::Cursor;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use image::imageops::FilterType;
use image::ImageFormat;
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput};
use crate::tools::media_more::qr_decode::load_image_input_bytes;

/// Inspects raster image metadata (format, dimensions, color type, aspect ratio, EXIF presence),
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
        "Inspect PNG/JPEG/WebP/GIF/BMP image metadata, strip EXIF/ancillary metadata, resize, or convert to Data URI"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Generator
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
        let img = image::load_from_memory_with_format(&raw_bytes, detected_fmt)
            .map_err(|e| ToolError::InvalidInput(format!("image decode failed: {e}")))?;

        let (w, h) = (img.width(), img.height());
        let color_type = format!("{:?}", img.color());
        let has_alpha = img.color().has_alpha();
        let has_exif_marker = detect_exif_or_metadata(&raw_bytes, detected_fmt);
        let gcd = gcd_u32(w, h).max(1);
        let aspect = format!("{}:{}", w / gcd, h / gcd);

        if mode == "inspect" {
            let structured = json!({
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
                "metadata_detected": has_exif_marker,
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
            other => {
                return Err(ToolError::InvalidOption {
                    key: "mode".to_owned(),
                    reason: format!("unsupported mode `{other}`"),
                });
            }
        };

        cancel.check()?;
        let processed = if max_w > 0 || max_h > 0 {
            let bound_w = if max_w > 0 { max_w } else { u32::MAX };
            let bound_h = if max_h > 0 { max_h } else { u32::MAX };
            if w > bound_w || h > bound_h {
                img.resize(bound_w, bound_h, FilterType::Lanczos3)
            } else {
                img
            }
        } else {
            img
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
            "data_uri": data_uri,
        });

        Ok(ToolOutput::with_structured(data_uri, structured))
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

fn detect_exif_or_metadata(bytes: &[u8], fmt: ImageFormat) -> bool {
    match fmt {
        ImageFormat::Jpeg => bytes.windows(4).any(|w| w == b"Exif" || w == b"http"),
        ImageFormat::Png => bytes
            .windows(4)
            .any(|w| matches!(w, b"eXIf" | b"tEXt" | b"iTXt" | b"zTXt")),
        ImageFormat::WebP => bytes.windows(4).any(|w| matches!(w, b"EXIF" | b"XMP ")),
        _ => false,
    }
}
