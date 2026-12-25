//! HTML entity encoding/decoding, Unicode `\uXXXX` escape/unescape,
//! Gzip / Zlib / Raw-Deflate compression & decompression, and string literal escape/unescape.

use std::fmt::Write as FmtWrite;
use std::io::{Read, Write};

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use base64::Engine;
use flate2::read::{DeflateDecoder, GzDecoder, ZlibDecoder};
use flate2::write::{DeflateEncoder, GzEncoder, ZlibEncoder};
use flate2::Compression;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Encodes HTML special characters into named or numeric entities.
pub struct HtmlEncodeTool;

impl Tool for HtmlEncodeTool {
    fn id(&self) -> &'static str {
        "html-encode"
    }

    fn name(&self) -> &'static str {
        "HTML Entity Encode"
    }

    fn summary(&self) -> &'static str {
        "Escape HTML characters (`&`, `<`, `>`, `\"`, `'`) or all non-ASCII codepoints into entities"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn inverse_tool_id(&self) -> Option<&'static str> {
        Some("html-decode")
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["htmle"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["html", "entity", "escape", "xss", "amp", "encode"]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::bool_opt(
            "encode_non_ascii",
            "Encode Non-ASCII",
            "Also encode non-ASCII Unicode characters as `&#xXXXX;` hex entities",
            false,
        )]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            "<button class=\"btn\">FerKit & GPUI</button>",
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
        let non_ascii = options.get_bool("encode_non_ascii", false);
        let mut out = String::with_capacity(raw.len() + 32);

        for (idx, ch) in raw.chars().enumerate() {
            if idx % 8192 == 0 {
                cancel.check()?;
            }
            match ch {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                '\'' => out.push_str("&#39;"),
                c if non_ascii && !c.is_ascii() => {
                    let _ = write!(&mut out, "&#x{:X};", c as u32);
                }
                c => out.push(c),
            }
        }
        Ok(ToolOutput::text(out))
    }
}

/// Decodes named, decimal (`&#123;`), and hex (`&#x1F680;`) HTML entities.
pub struct HtmlDecodeTool;

impl Tool for HtmlDecodeTool {
    fn id(&self) -> &'static str {
        "html-decode"
    }

    fn name(&self) -> &'static str {
        "HTML Entity Decode"
    }

    fn summary(&self) -> &'static str {
        "Decode named (`&amp;`, `&lt;`, `&nbsp;`) and numeric (`&#39;`, `&#x...;`) HTML entities"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn inverse_tool_id(&self) -> Option<&'static str> {
        Some("html-encode")
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["htmld"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["html", "entity", "unescape", "decode", "amp"]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        let markers = ["&lt;", "&gt;", "&amp;", "&quot;", "&#39;", "&nbsp;", "&#x"];
        let hits = markers.iter().filter(|m| s.contains(**m)).count();
        if hits >= 2 {
            Confidence::new(0.81)
        } else {
            Confidence::NONE
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            "&lt;button class=&quot;btn&quot;&gt;FerKit &amp; GPUI&lt;/button&gt;",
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
        let mut out = String::with_capacity(raw.len());
        let mut start = 0usize;
        // Feed `html-escape` in cancellation-friendly chunks, never splitting
        // inside an `&...;` entity reference.
        while start < raw.len() {
            cancel.check()?;
            let mut end = raw.len();
            let mut open_amp: Option<usize> = None;
            for (rel, ch) in raw[start..].char_indices() {
                let abs = start + rel;
                let abs_end = abs + ch.len_utf8();
                match ch {
                    '&' => open_amp = Some(abs),
                    ';' | '\n' => open_amp = None,
                    _ => {}
                }
                if abs_end - start >= 8192 {
                    end = match open_amp {
                        None => abs_end,
                        Some(amp) if amp > start => amp,
                        Some(_) => continue,
                    };
                    break;
                }
            }
            if end <= start {
                break;
            }
            html_escape::decode_html_entities_to_string(&raw[start..end], &mut out);
            start = end;
        }
        cancel.check()?;
        Ok(ToolOutput::text(out))
    }
}

/// Escapes non-ASCII characters into `\uXXXX` (JS/JSON) or `\u{XXXX}` (Rust) sequences.
pub struct UnicodeEscapeTool;

impl Tool for UnicodeEscapeTool {
    fn id(&self) -> &'static str {
        "unicode-escape"
    }

    fn name(&self) -> &'static str {
        "Unicode Escape"
    }

    fn summary(&self) -> &'static str {
        "Convert non-ASCII characters into `\\uXXXX` (JS/JSON) or `\\u{...}` (Rust) escapes"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn inverse_tool_id(&self) -> Option<&'static str> {
        Some("unicode-unescape")
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["unicode", "escape", "utf16", "codepoint", "cjk"]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "style",
                "Syntax Style",
                "`js` uses UTF-16 `\\uXXXX` surrogate pairs; `rust` uses `\\u{...}`",
                vec!["js", "rust"],
                "js",
            ),
            OptionSpec::bool_opt(
                "escape_ascii",
                "Escape All Characters",
                "Also escape printable ASCII characters",
                false,
            ),
        ]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("FerKit 极速百宝箱 🚀"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let style = options.get_str("style", "js");
        let escape_ascii = options.get_bool("escape_ascii", false);
        let mut out = String::with_capacity(raw.len() * 2);

        for (idx, ch) in raw.chars().enumerate() {
            if idx % 8192 == 0 {
                cancel.check()?;
            }
            if !escape_ascii && ch.is_ascii() {
                out.push(ch);
                continue;
            }
            if style == "rust" {
                let _ = write!(&mut out, "\\u{{{:04x}}}", ch as u32);
            } else {
                let mut buf = [0u16; 2];
                for unit in ch.encode_utf16(&mut buf) {
                    let _ = write!(&mut out, "\\u{unit:04x}");
                }
            }
        }
        Ok(ToolOutput::text(out))
    }
}

/// Unescapes `\uXXXX` (including UTF-16 surrogate pairs) and `\u{...}` into UTF-8 text.
pub struct UnicodeUnescapeTool;

impl Tool for UnicodeUnescapeTool {
    fn id(&self) -> &'static str {
        "unicode-unescape"
    }

    fn name(&self) -> &'static str {
        "Unicode Unescape"
    }

    fn summary(&self) -> &'static str {
        "Decode `\\uXXXX` (including UTF-16 surrogate pairs) and `\\u{...}` into UTF-8 text"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn inverse_tool_id(&self) -> Option<&'static str> {
        Some("unicode-escape")
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["unicode", "unescape", "decode", "utf8", "cjk"]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        if s.matches("\\u").count() >= 2 {
            Confidence::new(0.83)
        } else {
            Confidence::NONE
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("FerKit 极速百宝箱 🚀"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        _options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let chars: Vec<char> = raw.chars().collect();
        let mut out = String::with_capacity(raw.len());
        let mut i = 0;

        while i < chars.len() {
            if i % 8192 == 0 {
                cancel.check()?;
            }
            // Preserve escaped backslashes (`\\u0041` stays `\\u0041`, not `\A`).
            if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1] == '\\' {
                out.push('\\');
                out.push('\\');
                i += 2;
                continue;
            }
            if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1] == 'u' {
                if i + 2 < chars.len() && chars[i + 2] == '{' {
                    if let Some(rel_close) = chars[i + 3..].iter().position(|&c| c == '}') {
                        let hex_str: String = chars[i + 3..i + 3 + rel_close].iter().collect();
                        if let Ok(cp) = u32::from_str_radix(&hex_str, 16) {
                            if let Some(ch) = char::from_u32(cp) {
                                out.push(ch);
                                i += 4 + rel_close;
                                continue;
                            }
                        }
                    }
                } else if i + 6 <= chars.len() {
                    let hex_str: String = chars[i + 2..i + 6].iter().collect();
                    if let Ok(u1) = u16::from_str_radix(&hex_str, 16) {
                        // Check UTF-16 high/low surrogate pair
                        if (0xD800..=0xDBFF).contains(&u1)
                            && i + 12 <= chars.len()
                            && chars[i + 6] == '\\'
                            && chars[i + 7] == 'u'
                        {
                            let hex2: String = chars[i + 8..i + 12].iter().collect();
                            if let Ok(u2) = u16::from_str_radix(&hex2, 16) {
                                if let Some(Ok(ch)) = char::decode_utf16([u1, u2]).next() {
                                    out.push(ch);
                                    i += 12;
                                    continue;
                                }
                            }
                        }
                        if let Some(ch) = char::from_u32(u1 as u32) {
                            out.push(ch);
                            i += 6;
                            continue;
                        }
                    }
                }
            }
            out.push(chars[i]);
            i += 1;
        }
        Ok(ToolOutput::text(out))
    }
}

/// Compresses UTF-8 text using Gzip, Zlib, Raw Deflate, Brotli, or Zstd and outputs Base64 or Hex.
pub struct GzipCompressTool;

impl Tool for GzipCompressTool {
    fn id(&self) -> &'static str {
        "gzip-compress"
    }

    fn name(&self) -> &'static str {
        "Gzip / Brotli / Zstd Compress"
    }

    fn summary(&self) -> &'static str {
        "Compress UTF-8 text with Gzip, Zlib, Deflate, Brotli, or Zstd and emit Base64 or Hex"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn accepts_binary_input(&self) -> bool {
        true
    }

    fn inverse_tool_id(&self) -> Option<&'static str> {
        Some("gzip-decompress")
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["gzip", "brotli", "zstd", "compress"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "gzip", "zlib", "deflate", "brotli", "zstd", "compress", "base64",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "format",
                "Stream Format",
                "Compression framing format",
                vec!["gzip", "zlib", "deflate", "brotli", "zstd"],
                "gzip",
            ),
            OptionSpec::select_opt(
                "encoding",
                "Output Encoding",
                "Binary output representation",
                vec!["base64", "hex"],
                "base64",
            ),
            OptionSpec::int_opt(
                "level",
                "Compression Level",
                "1 (fastest) to 11 (best compression; clamped per algorithm)",
                6,
                Some(1),
                Some(11),
            ),
        ]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            r#"{"event":"checkout","sdk":"ferkit","ok":true}"#,
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_to_bytes()?;
        let format = options.get_str("format", "gzip");
        let encoding = options.get_str("encoding", "base64");
        let level_i = options.get_i64("level", 6).clamp(1, 11);
        let flate_level = Compression::new(level_i.clamp(1, 9) as u32);

        let compressed = match format {
            "gzip" => {
                let mut enc = GzEncoder::new(Vec::new(), flate_level);
                enc.write_all(&raw)
                    .and_then(|_| enc.finish())
                    .map_err(|e| ToolError::Execution(format!("gzip compress failed: {e}")))?
            }
            "zlib" => {
                let mut enc = ZlibEncoder::new(Vec::new(), flate_level);
                enc.write_all(&raw)
                    .and_then(|_| enc.finish())
                    .map_err(|e| ToolError::Execution(format!("zlib compress failed: {e}")))?
            }
            "deflate" => {
                let mut enc = DeflateEncoder::new(Vec::new(), flate_level);
                enc.write_all(&raw)
                    .and_then(|_| enc.finish())
                    .map_err(|e| ToolError::Execution(format!("deflate compress failed: {e}")))?
            }
            "brotli" => {
                let mut buf = Vec::new();
                {
                    let mut enc = brotli::CompressorWriter::new(&mut buf, 4096, level_i as u32, 22);
                    enc.write_all(&raw).map_err(|e| {
                        ToolError::Execution(format!("brotli compress failed: {e}"))
                    })?;
                }
                buf
            }
            "zstd" => {
                let z_level = (level_i * 2).clamp(1, 19) as i32;
                zstd::stream::encode_all(raw.as_slice(), z_level)
                    .map_err(|e| ToolError::Execution(format!("zstd compress failed: {e}")))?
            }
            other => {
                return Err(ToolError::InvalidOption {
                    key: "format".to_owned(),
                    reason: format!("unsupported format `{other}`"),
                });
            }
        };

        let text = match encoding {
            "hex" => hex::encode(&compressed),
            "base64" => STANDARD.encode(&compressed),
            other => {
                return Err(ToolError::InvalidOption {
                    key: "encoding".to_owned(),
                    reason: format!("unsupported encoding `{other}`"),
                });
            }
        };

        Ok(ToolOutput::with_structured(
            text.clone(),
            serde_json::json!({
                "format": format,
                "original_bytes": raw.len(),
                "compressed_bytes": compressed.len(),
                "encoded": text,
            }),
        ))
    }
}

/// Decompresses Base64 or Hex encoded Gzip / Zlib / Raw-Deflate / Brotli / Zstd streams back into UTF-8 text
/// with bounded output size protection against decompression bombs.
pub struct GzipDecompressTool;

impl Tool for GzipDecompressTool {
    fn id(&self) -> &'static str {
        "gzip-decompress"
    }

    fn name(&self) -> &'static str {
        "Gzip / Brotli / Zstd Decompress"
    }

    fn summary(&self) -> &'static str {
        "Decompress Base64 or Hex Gzip (`H4sI...`), Zlib, Deflate, Brotli, or Zstd payloads into UTF-8 text"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn accepts_binary_input(&self) -> bool {
        true
    }

    fn inverse_tool_id(&self) -> Option<&'static str> {
        Some("gzip-compress")
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["gunzip", "ungzip", "unbrotli", "unzstd", "decompress"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "gzip",
            "gunzip",
            "zlib",
            "deflate",
            "brotli",
            "zstd",
            "decompress",
            "h4si",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        // Gzip magic 0x1F 0x8B -> Base64 "H4sI", Hex "1f8b"
        // Zstd magic 0x28 0xB5 0x2F 0xFD -> Base64 "KLUv", Hex "28b52ffd"
        let is_gzip = (s.starts_with("H4sI") && s.len() >= 12 && !s.contains(char::is_whitespace))
            || (s.len() >= 20 && (s.starts_with("1f8b08") || s.starts_with("1F8B08")));
        let is_zstd = (s.starts_with("KLUv") && s.len() >= 12 && !s.contains(char::is_whitespace))
            || (s.len() >= 20 && s.to_ascii_lowercase().starts_with("28b52ffd"));
        if is_gzip || is_zstd {
            Confidence::new(0.94)
        } else {
            Confidence::NONE
        }
    }

    fn detect_bytes(&self, header: &[u8]) -> Confidence {
        if header.starts_with(&[0x1F, 0x8B]) {
            Confidence::new(0.88)
        } else if header.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) {
            Confidence::new(0.86)
        } else {
            Confidence::NONE
        }
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "format",
                "Stream Format",
                "`auto` detects Gzip, Zlib, and Zstd magic headers (falling back to Deflate/Brotli)",
                vec!["auto", "gzip", "zlib", "deflate", "brotli", "zstd"],
                "auto",
            ),
            OptionSpec::select_opt(
                "encoding",
                "Input Encoding",
                "Representation of compressed bytes (`auto` tries Base64 and Hex seamlessly)",
                vec!["auto", "base64", "hex"],
                "auto",
            ),
            OptionSpec::int_opt(
                "max_output_mib",
                "Max Output (MiB)",
                "Safety ceiling on decompressed size to prevent decompression bombs",
                64,
                Some(1),
                Some(256),
            ),
        ]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            "H4sIAGO/I2sAA6tWSi1LzStRslJKzkhNzs4vLVHSUSpOyQYKpKUWZWeCuPlAXklRaWotANzOqIotAAAA",
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let format = options.get_str("format", "auto");
        let encoding = options.get_str("encoding", "auto");
        let max_mib = options.get_i64("max_output_mib", 64).clamp(1, 256) as usize;
        let max_bytes = max_mib * 1024 * 1024;

        let candidates = if matches!(input, ToolInput::File(_) | ToolInput::Bytes(_)) {
            let file_bytes = input.try_to_bytes()?;
            if file_bytes.is_empty() {
                return Err(ToolError::InvalidInput(
                    "empty compressed payload".to_owned(),
                ));
            }
            let mut list = vec![file_bytes.clone()];
            if let Ok(as_utf8) = String::from_utf8(file_bytes) {
                let compact: String = as_utf8.chars().filter(|c| !c.is_whitespace()).collect();
                if !compact.is_empty() {
                    if let Ok(decoded) = decode_compressed_candidates(&compact, encoding) {
                        list.extend(decoded);
                    }
                }
            }
            list
        } else {
            let raw = input.try_borrow_text()?;
            let compact: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
            if compact.is_empty() {
                return Err(ToolError::InvalidInput(
                    "empty compressed payload".to_owned(),
                ));
            }
            decode_compressed_candidates(&compact, encoding)?
        };
        let mut last_err: Option<ToolError> = None;

        for bytes in candidates {
            match decompress_bounded(&bytes, format, max_bytes, cancel) {
                Ok(out_bytes) => {
                    let text = String::from_utf8(out_bytes).map_err(|e| {
                        ToolError::InvalidInput(format!(
                            "decompressed stream is not valid UTF-8: {e}"
                        ))
                    })?;
                    return Ok(ToolOutput::text(text));
                }
                Err(err) if err.is_cancelled() => return Err(err),
                Err(err) => last_err = Some(err),
            }
        }

        Err(last_err.unwrap_or_else(|| {
            ToolError::InvalidInput("failed to decode or decompress payload".to_owned())
        }))
    }
}

fn has_known_compression_magic(b: &[u8]) -> bool {
    b.starts_with(&[0x1F, 0x8B])
        || b.first() == Some(&0x78)
        || b.starts_with(&[0x28, 0xB5, 0x2F, 0xFD])
}

fn decode_compressed_candidates(compact: &str, encoding: &str) -> ToolResult<Vec<Vec<u8>>> {
    match encoding {
        "hex" => {
            let hex_candidate = compact
                .strip_prefix("0x")
                .or_else(|| compact.strip_prefix("0X"))
                .unwrap_or(compact);
            let bytes = hex::decode(hex_candidate)
                .map_err(|e| ToolError::InvalidInput(format!("invalid Hex payload: {e}")))?;
            Ok(vec![bytes])
        }
        "base64" => {
            let unpadded = compact.trim_end_matches('=');
            let bytes = STANDARD_NO_PAD
                .decode(unpadded)
                .or_else(|_| URL_SAFE_NO_PAD.decode(unpadded))
                .map_err(|e| ToolError::InvalidInput(format!("invalid Base64 payload: {e}")))?;
            Ok(vec![bytes])
        }
        "auto" => {
            let mut out = Vec::with_capacity(2);
            let hex_candidate = compact
                .strip_prefix("0x")
                .or_else(|| compact.strip_prefix("0X"))
                .unwrap_or(compact);
            let hex_bytes = if hex_candidate.len().is_multiple_of(2)
                && hex_candidate.bytes().all(|b| b.is_ascii_hexdigit())
            {
                hex::decode(hex_candidate).ok()
            } else {
                None
            };

            let unpadded = compact.trim_end_matches('=');
            let b64_bytes = STANDARD_NO_PAD
                .decode(unpadded)
                .or_else(|_| URL_SAFE_NO_PAD.decode(unpadded))
                .ok();

            let hex_has_magic = hex_bytes
                .as_deref()
                .is_some_and(has_known_compression_magic);
            let b64_has_magic = b64_bytes
                .as_deref()
                .is_some_and(has_known_compression_magic);

            if hex_has_magic || (!b64_has_magic && compact.starts_with("0x")) {
                if let Some(h) = hex_bytes {
                    out.push(h);
                }
                if let Some(b) = b64_bytes {
                    out.push(b);
                }
            } else {
                if let Some(b) = b64_bytes {
                    out.push(b);
                }
                if let Some(h) = hex_bytes {
                    out.push(h);
                }
            }

            if out.is_empty() {
                return Err(ToolError::InvalidInput(
                    "expected valid Base64 or Hex compressed payload".to_owned(),
                ));
            }
            Ok(out)
        }
        other => Err(ToolError::InvalidOption {
            key: "encoding".to_owned(),
            reason: format!("unsupported encoding `{other}`"),
        }),
    }
}

fn decompress_bounded(
    bytes: &[u8],
    format: &str,
    max_bytes: usize,
    cancel: &CancellationToken,
) -> ToolResult<Vec<u8>> {
    if format == "auto" {
        if bytes.starts_with(&[0x1F, 0x8B]) {
            return read_bounded(GzDecoder::new(bytes), "gzip", max_bytes, cancel);
        }
        if bytes.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) {
            let dec = zstd::stream::Decoder::new(bytes)
                .map_err(|e| ToolError::InvalidInput(format!("zstd header error: {e}")))?;
            return read_bounded(dec, "zstd", max_bytes, cancel);
        }
        if bytes.first() == Some(&0x78) {
            if let Ok(v) = read_bounded(ZlibDecoder::new(bytes), "zlib", max_bytes, cancel) {
                return Ok(v);
            }
        }
        // Raw deflate & brotli have no fixed magic prefix; try deflate then brotli.
        match read_bounded(DeflateDecoder::new(bytes), "deflate", max_bytes, cancel) {
            Ok(v) => return Ok(v),
            Err(e) if e.is_cancelled() => return Err(e),
            Err(_) => {}
        }
        return read_bounded(
            brotli::Decompressor::new(bytes, 4096),
            "brotli",
            max_bytes,
            cancel,
        );
    }

    match format {
        "gzip" => read_bounded(GzDecoder::new(bytes), "gzip", max_bytes, cancel),
        "zlib" => read_bounded(ZlibDecoder::new(bytes), "zlib", max_bytes, cancel),
        "deflate" => read_bounded(DeflateDecoder::new(bytes), "deflate", max_bytes, cancel),
        "brotli" => read_bounded(
            brotli::Decompressor::new(bytes, 4096),
            "brotli",
            max_bytes,
            cancel,
        ),
        "zstd" => {
            let dec = zstd::stream::Decoder::new(bytes)
                .map_err(|e| ToolError::InvalidInput(format!("zstd header error: {e}")))?;
            read_bounded(dec, "zstd", max_bytes, cancel)
        }
        other => Err(ToolError::InvalidOption {
            key: "format".to_owned(),
            reason: format!("unsupported format `{other}`"),
        }),
    }
}

fn read_bounded<R: Read>(
    mut reader: R,
    label: &str,
    max_bytes: usize,
    cancel: &CancellationToken,
) -> ToolResult<Vec<u8>> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 32 * 1024];
    loop {
        cancel.check()?;
        let n = reader
            .read(&mut chunk)
            .map_err(|e| ToolError::InvalidInput(format!("{label} decompress error: {e}")))?;
        if n == 0 {
            break;
        }
        if out.len().saturating_add(n) > max_bytes {
            return Err(ToolError::InvalidInput(format!(
                "{label} decompressed output exceeds safety limit ({} MiB); possible decompression bomb",
                max_bytes / (1024 * 1024)
            )));
        }
        out.extend_from_slice(&chunk[..n]);
    }
    Ok(out)
}

/// Escapes or unescapes string literals for JSON, Shell, or SQL.
pub struct StringEscapeTool;

impl Tool for StringEscapeTool {
    fn id(&self) -> &'static str {
        "string-escape"
    }

    fn name(&self) -> &'static str {
        "String Literal Escape / Unescape"
    }

    fn summary(&self) -> &'static str {
        "Escape or unescape string literals for JSON/JS, POSIX Shell, or SQL"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "escape", "unescape", "quote", "string", "shell", "json", "sql",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Direction",
                "Escape raw text into a literal or unescape a quoted literal",
                vec!["escape", "unescape"],
                "escape",
            ),
            OptionSpec::select_opt(
                "syntax",
                "Target Syntax",
                "Quoting and escape convention",
                vec!["json", "shell", "sql"],
                "json",
            ),
        ]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("line 1: \"hello\"\nline 2: 'ferkit'"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let mode = options.get_str("mode", "escape");
        let syntax = options.get_str("syntax", "json");

        let out = match (mode, syntax) {
            ("escape", "json") => serde_json::to_string(raw.as_ref())
                .map_err(|e| ToolError::Execution(e.to_string()))?,
            ("unescape", "json") => {
                let s = raw.trim();
                if s.starts_with('"') && s.ends_with('"') && s.len() >= 2 {
                    serde_json::from_str::<String>(s)
                        .map_err(|e| ToolError::InvalidInput(format!("invalid JSON string: {e}")))?
                } else {
                    let wrapped = format!("\"{s}\"");
                    serde_json::from_str::<String>(&wrapped)
                        .map_err(|e| ToolError::InvalidInput(format!("invalid escapes: {e}")))?
                }
            }
            ("escape", "shell") => format!("'{}'", raw.replace('\'', "'\"'\"'")),
            ("unescape", "shell") => unescape_shell_literal(raw.trim()),
            ("escape", "sql") => format!("'{}'", raw.replace('\'', "''")),
            ("unescape", "sql") => {
                let s = raw.trim();
                if s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2 {
                    s[1..s.len() - 1].replace("''", "'")
                } else {
                    s.replace("''", "'")
                }
            }
            _ => {
                return Err(ToolError::InvalidOption {
                    key: "syntax".to_owned(),
                    reason: format!("unsupported mode/syntax `{mode}/{syntax}`"),
                });
            }
        };

        Ok(ToolOutput::text(out))
    }
}

fn unescape_shell_literal(s: &str) -> String {
    if s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2 {
        return s[1..s.len() - 1].replace("'\"'\"'", "'");
    }
    if s.starts_with('"') && s.ends_with('"') && s.len() >= 2 {
        let mut out = String::with_capacity(s.len());
        let mut chars = s[1..s.len() - 1].chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next() {
                    Some(esc @ ('"' | '\\' | '$' | '`' | '\n')) => out.push(esc),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(ch);
            }
        }
        return out;
    }
    // Unquoted POSIX shell backslash unescape
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(next_ch) = chars.next() {
                out.push(next_ch);
            }
        } else {
            out.push(ch);
        }
    }
    out
}
