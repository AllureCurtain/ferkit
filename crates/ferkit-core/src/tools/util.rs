//! Shared low-level helpers reused by tool modules across categories.

#![allow(dead_code)]

use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use base64::Engine;

use crate::error::{ToolError, ToolResult};
use crate::tool::ToolInput;

pub(crate) fn strip_data_uri(raw: &str) -> Option<(&str, &str)> {
    let rest = raw.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let meta_trimmed = meta.trim();
    if !meta_trimmed.to_ascii_lowercase().ends_with(";base64") {
        return None;
    }
    let mime = meta_trimmed[..meta_trimmed.len() - ";base64".len()].trim();
    let mime_resolved = if mime.is_empty() {
        "application/octet-stream"
    } else {
        mime
    };
    Some((mime_resolved, payload))
}

pub(crate) fn decode_base64_auto(s: &str) -> Result<Vec<u8>, base64::DecodeError> {
    let unpadded = s.trim_end_matches('=');
    if unpadded.contains('-') || unpadded.contains('_') {
        URL_SAFE_NO_PAD.decode(unpadded)
    } else {
        STANDARD_NO_PAD
            .decode(unpadded)
            .or_else(|_| URL_SAFE_NO_PAD.decode(unpadded))
    }
}

pub(crate) fn hex_bytes(bytes: &[u8]) -> String {
    hex::encode(bytes)
}

pub(crate) fn decode_hex_clean(raw: &str) -> ToolResult<Vec<u8>> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    let filtered: Vec<u8> = stripped
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'_' && *b != b':')
        .collect();
    if !filtered.len().is_multiple_of(2) {
        return Err(ToolError::InvalidInput(
            "hex input must contain an even number of hex digits".to_owned(),
        ));
    }
    hex::decode(&filtered).map_err(|e| ToolError::InvalidInput(format!("invalid hex: {e}")))
}

pub(crate) fn extract_pair(input: &ToolInput) -> ToolResult<(String, String)> {
    match input {
        ToolInput::Pair { left, right } => Ok((left.clone(), right.clone())),
        ToolInput::RopePair { left, right } => Ok((left.to_string(), right.to_string())),
        _ => {
            let text = input.try_to_text()?;
            if let Some((a, b)) = text.split_once("\n---\n") {
                Ok((a.to_owned(), b.to_owned()))
            } else {
                Err(ToolError::InvalidInput(
                    "two-pane input required: pass Pair input or separate left and right documents with `\\n---\\n`"
                        .to_owned(),
                ))
            }
        }
    }
}
