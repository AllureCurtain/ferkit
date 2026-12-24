//! Shared, bounded raster decoding for generators and image editing.
#[cfg(feature = "generate-media-core")]
use super::util::{decode_base64_auto, strip_data_uri};
#[cfg(feature = "generate-media-core")]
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

#[cfg(feature = "generate-media-core")]
const MAX_IMAGE_INPUT_BYTES: usize = 64 * 1024 * 1024;

#[cfg(feature = "generate-media-core")]
/// Resolves image bytes from `ToolInput::File`, `ToolInput::Bytes`, `ToolInput::Stdin`, an image Data URI, or Base64 text.
pub(crate) fn load_image_input_bytes(input: &ToolInput) -> ToolResult<Vec<u8>> {
    if matches!(
        input,
        ToolInput::File(_) | ToolInput::Bytes(_) | ToolInput::Stdin
    ) {
        let mut data = Vec::new();
        input.for_each_chunk(|chunk| {
            if data.len().saturating_add(chunk.len()) > MAX_IMAGE_INPUT_BYTES {
                return Err(ToolError::InvalidInput(
                    "image input exceeds 64 MiB limit".to_owned(),
                ));
            }
            data.extend_from_slice(chunk);
            Ok(())
        })?;
        return Ok(data);
    }
    let mut raw = Vec::new();
    input.for_each_chunk(|chunk| {
        if raw.len().saturating_add(chunk.len()) > MAX_IMAGE_INPUT_BYTES * 2 {
            return Err(ToolError::InvalidInput(
                "image input exceeds 64 MiB limit".to_owned(),
            ));
        }
        raw.extend_from_slice(chunk);
        Ok(())
    })?;
    let text = std::str::from_utf8(&raw)
        .map_err(|e| ToolError::InvalidInput(format!("input bytes are not valid UTF-8: {e}")))?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(ToolError::InvalidInput(
            "drop/open an image file, pass `--file <image>`, or paste a Base64 / `data:image/...;base64,...` string"
                .to_owned(),
        ));
    }

    // Data URI or Base64 image payload (never resolve arbitrary text as local filesystem paths).
    let b64_payload = strip_data_uri(trimmed).map_or(trimmed, |(_, payload)| payload);
    if let Ok(bytes) = decode_base64_auto(b64_payload) {
        if bytes.len() > MAX_IMAGE_INPUT_BYTES {
            return Err(ToolError::InvalidInput(
                "image input exceeds 64 MiB limit".to_owned(),
            ));
        }
        if image::guess_format(&bytes).is_ok() {
            return Ok(bytes);
        }
    }

    Err(ToolError::InvalidInput(
        "input is not a valid Base64 or Data URI image payload (pass a local file via `--file` or binary input)"
            .to_owned(),
    ))
}
