//! High-frequency encoders and decoders: Base64 (Standard / URL-Safe / Data URI / binary files), URL, and Hex.

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};
use crate::tools::util::{decode_base64_auto, strip_data_uri};

/// Base64 encoder (Standard, URL-Safe, Data URI, and raw binary files).
pub struct Base64EncodeTool;

impl Tool for Base64EncodeTool {
    fn id(&self) -> &'static str {
        "base64-encode"
    }

    fn name(&self) -> &'static str {
        "Base64 Encode"
    }

    fn summary(&self) -> &'static str {
        "Encode UTF-8 text or binary files into Standard/URL-Safe Base64 or `data:` URI"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn accepts_binary_input(&self) -> bool {
        true
    }

    fn supports_streaming_stdin(&self) -> bool {
        true
    }

    fn inverse_tool_id(&self) -> Option<&'static str> {
        Some("base64-decode")
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["b64e", "b64-enc", "data-uri"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["base64", "encode", "b64", "urlsafe", "datauri", "file"]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::bool_opt(
                "url_safe",
                "URL-Safe Alphabet",
                "Use `-` and `_` instead of `+` and `/`",
                false,
            ),
            OptionSpec::bool_opt(
                "no_pad",
                "Omit Padding",
                "Strip trailing `=` padding characters",
                false,
            ),
            OptionSpec::bool_opt(
                "data_uri",
                "Emit Data URI",
                "Wrap Base64 output as `data:<mime>;base64,...`",
                false,
            ),
            OptionSpec::text_opt(
                "mime_type",
                "MIME Type",
                "MIME type for Data URI (`auto` sniffs magic bytes / file extension)",
                "auto",
            ),
        ]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("FerKit offline Rust + GPUI toolbox"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        use std::io::Write;
        let url_safe = options.get_bool("url_safe", false);
        let no_pad = options.get_bool("no_pad", false);
        let data_uri = options.get_bool("data_uri", false);
        let mime_opt = options.get_str("mime_type", "auto").trim();

        let engine = match (url_safe, no_pad) {
            (false, false) => &STANDARD,
            (false, true) => &STANDARD_NO_PAD,
            (true, false) => &URL_SAFE,
            (true, true) => &URL_SAFE_NO_PAD,
        };
        let mut writer = base64::write::EncoderWriter::new(Vec::new(), engine);
        // MIME auto-detection validates complete JSON and UTF-8, including bytes after the header.
        let sniff = data_uri && (mime_opt.is_empty() || mime_opt.eq_ignore_ascii_case("auto"));
        let mut sample = Vec::new();
        let mut length = 0;
        input.for_each_chunk(|chunk| {
            cancel.check()?;
            if sniff {
                sample.extend_from_slice(chunk);
            }
            length += chunk.len();
            writer
                .write_all(chunk)
                .map_err(|e| ToolError::Execution(e.to_string()))
        })?;
        let bytes = writer
            .finish()
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        let encoded = String::from_utf8(bytes).map_err(|e| ToolError::Execution(e.to_string()))?;
        if data_uri {
            let mime = if mime_opt.is_empty() || mime_opt.eq_ignore_ascii_case("auto") {
                sniff_mime_type(&sample, input)
            } else {
                mime_opt.to_owned()
            };
            let uri = format!("data:{mime};base64,{encoded}");
            Ok(ToolOutput::with_structured(
                uri.clone(),
                json!({
                    "mime_type": mime,
                    "raw_bytes": length,
                    "data_uri": uri,
                }),
            ))
        } else {
            Ok(ToolOutput::text(encoded))
        }
    }
}

/// Base64 decoder supporting Standard, URL-Safe, and `data:<mime>;base64,...` URIs automatically.
pub struct Base64DecodeTool;

impl Tool for Base64DecodeTool {
    fn id(&self) -> &'static str {
        "base64-decode"
    }

    fn name(&self) -> &'static str {
        "Base64 Decode"
    }

    fn summary(&self) -> &'static str {
        "Decode Standard, URL-Safe, or Data URI Base64 payloads into UTF-8 text, Hex, or binary inspection"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn inverse_tool_id(&self) -> Option<&'static str> {
        Some("base64-encode")
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["b64d", "b64-dec"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["base64", "decode", "b64", "urlsafe", "datauri"]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        if let Some((_, payload)) = strip_data_uri(s) {
            if payload.len() >= 4 {
                return Confidence::new(0.90);
            }
        }
        if s.len() < 8 || s.contains('.') || s.contains(char::is_whitespace) {
            return Confidence::NONE;
        }
        let valid_chars = s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'-' | b'_' | b'='));
        if !valid_chars {
            return Confidence::NONE;
        }
        let prefix_len = if s.len() > 512 { 512 & !3 } else { s.len() };
        let prefix = &s[..prefix_len];
        if let Ok(bytes) = decode_base64_auto(prefix) {
            let valid_prefix = match std::str::from_utf8(&bytes) {
                Ok(valid) => Some(valid),
                Err(err) if err.error_len().is_none() && prefix_len < s.len() => {
                    std::str::from_utf8(&bytes[..err.valid_up_to()]).ok()
                }
                Err(_) => None,
            };
            if let Some(decoded) = valid_prefix {
                if !decoded.is_empty()
                    && decoded
                        .chars()
                        .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
                {
                    return Confidence::new(0.72);
                }
            }
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "output_format",
            "Output Format",
            "`utf8` decodes text; `hex` outputs raw bytes as hex; `inspect` reports detected MIME/size",
            vec!["utf8", "hex", "inspect"],
            "utf8",
        )]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            "RmVyS2l0IG9mZmxpbmUgUnVzdCArIEdQVUkgdG9vbGJveA==",
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let trimmed = raw.trim();
        let (declared_mime, payload_slice) = match strip_data_uri(trimmed) {
            Some((mime, body)) => (Some(mime.to_owned()), body),
            None => (None, trimmed),
        };
        let compact: String = payload_slice
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        if compact.is_empty() {
            return Err(ToolError::InvalidInput("empty Base64 input".to_owned()));
        }
        let bytes = decode_base64_auto(&compact)
            .map_err(|e| ToolError::InvalidInput(format!("invalid Base64 payload: {e}")))?;

        let output_format = options.get_str("output_format", "utf8");
        match output_format {
            "utf8" => {
                let decoded = String::from_utf8(bytes).map_err(|e| {
                    ToolError::InvalidInput(format!(
                        "decoded bytes are not valid UTF-8 ({e}); switch `output_format` to `hex` or `inspect` for binary payloads"
                    ))
                })?;
                Ok(ToolOutput::text(decoded))
            }
            "hex" => Ok(ToolOutput::with_structured(
                hex::encode(&bytes),
                json!({
                    "declared_mime": declared_mime,
                    "detected_mime": sniff_mime_bytes(&bytes),
                    "byte_length": bytes.len(),
                    "hex": hex::encode(&bytes),
                }),
            )),
            "inspect" => {
                let detected_mime = sniff_mime_bytes(&bytes);
                let utf8_preview = std::str::from_utf8(&bytes)
                    .ok()
                    .map(|s| s.chars().take(200).collect::<String>());
                let hex_preview = hex::encode(&bytes[..bytes.len().min(64)]);
                let structured = json!({
                    "declared_mime": declared_mime,
                    "detected_mime": detected_mime,
                    "byte_length": bytes.len(),
                    "is_utf8": utf8_preview.is_some(),
                    "utf8_preview": utf8_preview,
                    "hex_prefix": hex_preview,
                });
                let pretty = serde_json::to_string_pretty(&structured)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(pretty, structured))
            }
            other => Err(ToolError::InvalidOption {
                key: "output_format".to_owned(),
                reason: format!("unsupported output_format `{other}`"),
            }),
        }
    }
}

pub(crate) fn sniff_mime_type(bytes: &[u8], input: &ToolInput) -> String {
    if let ToolInput::File(path) = input {
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let ext_lower = ext.to_ascii_lowercase();
            let from_ext = match ext_lower.as_str() {
                "png" => Some("image/png"),
                "jpg" | "jpeg" => Some("image/jpeg"),
                "gif" => Some("image/gif"),
                "webp" => Some("image/webp"),
                "svg" => Some("image/svg+xml"),
                "ico" => Some("image/x-icon"),
                "bmp" => Some("image/bmp"),
                "pdf" => Some("application/pdf"),
                "wasm" => Some("application/wasm"),
                "json" => Some("application/json"),
                "xml" => Some("application/xml"),
                "html" | "htm" => Some("text/html"),
                "css" => Some("text/css"),
                "js" | "mjs" => Some("text/javascript"),
                "woff" => Some("font/woff"),
                "woff2" => Some("font/woff2"),
                "ttf" => Some("font/ttf"),
                "otf" => Some("font/otf"),
                "mp3" => Some("audio/mpeg"),
                "mp4" => Some("video/mp4"),
                "zip" => Some("application/zip"),
                "gz" => Some("application/gzip"),
                _ => None,
            };
            if let Some(m) = from_ext {
                return m.to_owned();
            }
        }
    }
    sniff_mime_bytes(bytes).to_owned()
}

pub(crate) fn sniff_mime_bytes(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "image/jpeg"
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        "image/gif"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else if bytes.starts_with(b"BM") {
        "image/bmp"
    } else if bytes.starts_with(b"%PDF-") {
        "application/pdf"
    } else if bytes.starts_with(b"\x00asm") {
        "application/wasm"
    } else if bytes.starts_with(&[0x1f, 0x8b]) {
        "application/gzip"
    } else if bytes.starts_with(b"PK\x03\x04") {
        "application/zip"
    } else if bytes.starts_with(b"wOF2") {
        "font/woff2"
    } else if let Ok(s) = std::str::from_utf8(bytes) {
        let trimmed = s.trim_start();
        if trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && trimmed.contains("<svg"))
        {
            "image/svg+xml"
        } else if (trimmed.starts_with('{') || trimmed.starts_with('['))
            && serde_json::from_str::<serde_json::Value>(trimmed).is_ok()
        {
            "application/json"
        } else {
            "text/plain;charset=utf-8"
        }
    } else {
        "application/octet-stream"
    }
}

/// Percent-encodes URL components.
pub struct UrlEncodeTool;

impl Tool for UrlEncodeTool {
    fn id(&self) -> &'static str {
        "url-encode"
    }

    fn name(&self) -> &'static str {
        "URL Encode"
    }

    fn summary(&self) -> &'static str {
        "Percent-encode special characters for URLs and query parameters"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn inverse_tool_id(&self) -> Option<&'static str> {
        Some("url-decode")
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["urlencode"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["url", "percent", "encode", "uri", "query"]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            "https://example.com/search?q=ferkit rust+gpui&lang=zh-CN",
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        _options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        Ok(ToolOutput::text(urlencoding::encode(&raw).into_owned()))
    }
}

/// Decodes percent-encoded URL strings.
pub struct UrlDecodeTool;

impl Tool for UrlDecodeTool {
    fn id(&self) -> &'static str {
        "url-decode"
    }

    fn name(&self) -> &'static str {
        "URL Decode"
    }

    fn summary(&self) -> &'static str {
        "Decode percent-encoded (`%XX`) URL strings into UTF-8 text"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn inverse_tool_id(&self) -> Option<&'static str> {
        Some("url-encode")
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["urldecode"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["url", "percent", "decode", "uri", "query"]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        let mut limit = s.len().min(1024);
        while limit > 0 && !s.is_char_boundary(limit) {
            limit -= 1;
        }
        if limit < s.len() {
            let raw = s.as_bytes();
            if limit >= 1 && raw[limit - 1] == b'%' {
                limit -= 1;
            } else if limit >= 2 && raw[limit - 2] == b'%' {
                limit -= 2;
            }
        }
        let prefix = &s[..limit];
        let bytes = prefix.as_bytes();
        let mut pct_hits = 0usize;
        let mut i = 0;
        while i + 2 < bytes.len() {
            if bytes[i] == b'%'
                && bytes[i + 1].is_ascii_hexdigit()
                && bytes[i + 2].is_ascii_hexdigit()
            {
                pct_hits += 1;
                i += 3;
            } else {
                i += 1;
            }
        }
        let has_single_pct = pct_hits == 1 && !prefix.contains(' ') && s.len() >= 12;
        if pct_hits >= 2 || has_single_pct {
            let decode_ok = if limit < s.len() {
                let mut end = prefix.len();
                let mut ok = urlencoding::decode(&prefix[..end]).is_ok();
                for _ in 0..3 {
                    if ok || end < 3 {
                        break;
                    }
                    let pb = prefix.as_bytes();
                    if pb[end - 3] == b'%'
                        && pb[end - 2].is_ascii_hexdigit()
                        && pb[end - 1].is_ascii_hexdigit()
                    {
                        end -= 3;
                        ok = urlencoding::decode(&prefix[..end]).is_ok();
                    } else {
                        break;
                    }
                }
                ok
            } else {
                urlencoding::decode(prefix).is_ok()
            };
            if decode_ok {
                return Confidence::new(0.80);
            }
        }
        Confidence::NONE
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            "https%3A%2F%2Fexample.com%2Fsearch%3Fq%3Dferkit%20rust%2Bgpui",
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        _options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let decoded = urlencoding::decode(&raw)
            .map_err(|e| ToolError::InvalidInput(format!("invalid URL encoding: {e}")))?;
        Ok(ToolOutput::text(decoded.into_owned()))
    }
}

/// Encodes UTF-8 bytes as hexadecimal strings.
pub struct HexEncodeTool;

impl Tool for HexEncodeTool {
    fn id(&self) -> &'static str {
        "hex-encode"
    }

    fn name(&self) -> &'static str {
        "Hex Encode"
    }

    fn summary(&self) -> &'static str {
        "Encode UTF-8 text into lowercase or uppercase hexadecimal bytes"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn accepts_binary_input(&self) -> bool {
        true
    }

    fn supports_streaming_stdin(&self) -> bool {
        true
    }

    fn inverse_tool_id(&self) -> Option<&'static str> {
        Some("hex-decode")
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["hex", "encode", "bytes", "base16"]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::bool_opt(
            "uppercase",
            "Uppercase",
            "Emit uppercase hex digits (`0-9A-F`)",
            false,
        )]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("FerKit"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let upper = options.get_bool("uppercase", false);
        let mut out = String::new();
        input.for_each_chunk(|chunk| {
            cancel.check()?;
            if upper {
                out.push_str(&hex::encode_upper(chunk));
            } else {
                out.push_str(&hex::encode(chunk));
            }
            Ok(())
        })?;
        Ok(ToolOutput::text(out))
    }
}

/// Decodes hexadecimal byte strings back into UTF-8 text.
pub struct HexDecodeTool;

impl Tool for HexDecodeTool {
    fn id(&self) -> &'static str {
        "hex-decode"
    }

    fn name(&self) -> &'static str {
        "Hex Decode"
    }

    fn summary(&self) -> &'static str {
        "Decode hexadecimal byte strings into UTF-8 text"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn inverse_tool_id(&self) -> Option<&'static str> {
        Some("hex-encode")
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["hex", "decode", "bytes", "base16"]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let trimmed = sample.trim();
        let s = trimmed
            .strip_prefix("0x")
            .or_else(|| trimmed.strip_prefix("0X"))
            .unwrap_or(trimmed);
        if s.len() >= 12
            && s.len().is_multiple_of(2)
            && !s.contains(char::is_whitespace)
            && s.bytes().all(|b| b.is_ascii_hexdigit())
        {
            let prefix_len = s.len().min(128);
            if let Ok(bytes) = hex::decode(&s[..prefix_len]) {
                let valid_prefix = match std::str::from_utf8(&bytes) {
                    Ok(valid) => Some(valid),
                    Err(err) if err.error_len().is_none() && prefix_len < s.len() => {
                        // A multi-byte UTF-8 char straddled the 64-byte sample boundary.
                        std::str::from_utf8(&bytes[..err.valid_up_to()]).ok()
                    }
                    Err(_) => None,
                };
                if let Some(decoded) = valid_prefix {
                    if !decoded.is_empty()
                        && decoded
                            .chars()
                            .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
                    {
                        return Confidence::new(0.66);
                    }
                }
            }
        }
        Confidence::NONE
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("4665724b6974"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        _options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let trimmed = raw.trim();
        let stripped = trimmed
            .strip_prefix("0x")
            .or_else(|| trimmed.strip_prefix("0X"))
            .unwrap_or(trimmed);
        let clean: Vec<u8> = stripped
            .bytes()
            .filter(|b| !b.is_ascii_whitespace())
            .collect();
        if !clean.len().is_multiple_of(2) {
            return Err(ToolError::InvalidInput(
                "hex input must have an even number of hex digits".to_owned(),
            ));
        }
        let bytes = hex::decode(&clean)
            .map_err(|e| ToolError::InvalidInput(format!("invalid hex input: {e}")))?;
        let decoded = String::from_utf8(bytes)
            .map_err(|e| ToolError::InvalidInput(format!("decoded bytes are not UTF-8: {e}")))?;
        Ok(ToolOutput::text(decoded))
    }
}
