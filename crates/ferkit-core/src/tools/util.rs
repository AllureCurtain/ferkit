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
    input
        .try_borrow_pair()?
        .map(|(l, r)| (l.into_owned(), r.into_owned()))
        .ok_or_else(|| {
            ToolError::InvalidInput(
                "two-pane input required: pass Pair input or separate left and right documents with `\\n---\\n` or `\\n===\\n`"
                    .to_owned(),
            )
        })
}

/// Shared Unicode-aware slug rules for URL slugs and Git branch components.
pub(crate) fn slug(raw: &str, sep: &str, cancel: &crate::CancellationToken) -> ToolResult<String> {
    let mut slug = String::with_capacity(raw.len());
    let mut prev_sep = true;

    for (idx, ch) in raw.chars().enumerate() {
        if idx.is_multiple_of(16_384) {
            cancel.check()?;
        }
        let mapped = fold_latin_accent(ch);
        if mapped.is_ascii_alphanumeric() {
            slug.push(mapped.to_ascii_lowercase());
            prev_sep = false;
        } else if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                slug.push(lc);
            }
            prev_sep = false;
        } else if !prev_sep {
            slug.push_str(sep);
            prev_sep = true;
        }
    }
    while !sep.is_empty() && slug.ends_with(sep) {
        let new_len = slug.len() - sep.len();
        slug.truncate(new_len);
    }
    Ok(slug)
}

fn fold_latin_accent(ch: char) -> char {
    match ch {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => 'a',
        'è' | 'é' | 'ê' | 'ë' | 'È' | 'É' | 'Ê' | 'Ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'Ì' | 'Í' | 'Î' | 'Ï' => 'i',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => 'u',
        'ñ' | 'Ñ' => 'n',
        'ç' | 'Ç' => 'c',
        'ý' | 'ÿ' | 'Ý' => 'y',
        other => other,
    }
}

/// Welford's recurrence for a running mean and sum of squared deviations.
pub(crate) fn update_moments(mean: &mut f64, m2: &mut f64, count: usize, x: f64) {
    let delta = x - *mean;
    *mean += delta / count as f64;
    *m2 += delta * (x - *mean);
}
