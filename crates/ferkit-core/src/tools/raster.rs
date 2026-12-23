//! Shared, bounded raster decoding for generators and image editing.
#[cfg(feature = "generate-media")]
use super::util::{decode_base64_auto, strip_data_uri};
#[cfg(feature = "generate-media")]
use crate::ToolInput;
use crate::{ToolError, ToolResult};
use image::ImageDecoder;

/// Decodes a raster image with bounded memory and pixel dimensions (64 MiB ceiling)
/// to protect against PNG/JPEG/WebP decompression bombs.
pub(crate) fn decode_image_bounded(
    bytes: &[u8],
    known_format: Option<image::ImageFormat>,
) -> ToolResult<image::DynamicImage> {
    let mut reader = match known_format {
        Some(fmt) => image::ImageReader::with_format(std::io::Cursor::new(bytes), fmt),
        None => image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| ToolError::InvalidInput(format!("unrecognized image format: {e}")))?,
    };
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(64 * 1024 * 1024);
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    reader.limits(limits);
    let decoder = reader
        .into_decoder()
        .map_err(|e| ToolError::InvalidInput(format!("failed to decode image: {e}")))?;
    let (width, height) = decoder.dimensions();
    if width == 0
        || height == 0
        || u64::from(width) * u64::from(height) > 16 * 1024 * 1024
        || decoder.total_bytes() > 64 * 1024 * 1024
    {
        return Err(ToolError::InvalidInput(
            "failed to decode image: exceeds pixel budget or has empty dimensions".into(),
        ));
    }
    image::DynamicImage::from_decoder(decoder)
        .map_err(|e| ToolError::InvalidInput(format!("failed to decode image: {e}")))
}

#[cfg(feature = "generate-media")]
/// Resolves image bytes from `ToolInput::File`, `ToolInput::Bytes`, an image Data URI, Base64 text, or a file path string.
pub(crate) fn load_image_input_bytes(input: &ToolInput) -> ToolResult<Vec<u8>> {
    if matches!(input, ToolInput::File(_) | ToolInput::Bytes(_)) {
        return input.try_to_bytes();
    }
    let text = input.try_to_text()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(ToolError::InvalidInput(
            "drop/open an image file, pass `--file <image>`, or paste a Base64 / `data:image/...;base64,...` string"
                .to_owned(),
        ));
    }

    // 1. Data URI or Base64 image payload
    let b64_payload = strip_data_uri(trimmed).map_or(trimmed, |(_, payload)| payload);
    if let Ok(bytes) = decode_base64_auto(b64_payload) {
        if image::guess_format(&bytes).is_ok() {
            return Ok(bytes);
        }
    }

    // 2. Local file path pasted directly into input editor
    let path = std::path::Path::new(trimmed);
    if path.is_file() {
        return std::fs::read(path).map_err(|e| {
            ToolError::InvalidInput(format!("failed to read image file `{trimmed}`: {e}"))
        });
    }

    Err(ToolError::InvalidInput(
        "input is neither a valid Base64/Data URI image nor an existing local image file path"
            .to_owned(),
    ))
}
