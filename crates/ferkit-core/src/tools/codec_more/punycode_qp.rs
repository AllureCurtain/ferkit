//! IDNA Punycode, Quoted-Printable (RFC 2045), and MIME Header (RFC 2047) codec (`punycode-qp`).

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput};

/// Converts Internationalized Domain Names (IDNA Punycode), Quoted-Printable bodies,
/// and MIME RFC 2047 encoded email headers.
pub struct PunycodeQpTool;

impl Tool for PunycodeQpTool {
    fn id(&self) -> &'static str {
        "punycode-qp"
    }

    fn name(&self) -> &'static str {
        "Punycode / Quoted-Printable / MIME"
    }

    fn summary(&self) -> &'static str {
        "Encode or decode IDNA Punycode domains, Quoted-Printable text, and MIME RFC 2047 headers"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["punycode", "idna", "quoted-printable", "qp", "rfc2047"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "punycode",
            "idna",
            "xn--",
            "domain",
            "quoted-printable",
            "mime",
            "rfc2047",
            "email",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "mode",
            "Mode",
            "Select Punycode, Quoted-Printable, or MIME RFC 2047 encode/decode",
            vec![
                "punycode-encode",
                "punycode-decode",
                "qp-encode",
                "qp-decode",
                "mime-header-encode-b",
                "mime-header-encode-q",
                "mime-header-decode",
            ],
            "punycode-encode",
        )]
    }

    fn detect(&self, input: &str) -> Confidence {
        let t = input.trim();
        if t.contains("xn--") && !t.contains('\n') {
            return Confidence::new(0.85);
        }
        if t.contains("=?UTF-8?") || t.contains("=?utf-8?") {
            return Confidence::new(0.90);
        }
        Confidence::NONE
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let text = input.try_to_text()?;
        let mode = options.get_str("mode", "punycode-encode");

        match mode {
            "punycode-encode" => {
                let mut results = Vec::new();
                for line in text.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let ascii = idna::domain_to_ascii(trimmed).map_err(|e| {
                        ToolError::InvalidInput(format!("IDNA encode error for `{trimmed}`: {e:?}"))
                    })?;
                    results.push(ascii);
                }
                let out = results.join("\n");
                Ok(ToolOutput::with_structured(
                    out,
                    json!({ "mode": mode, "domains": results }),
                ))
            }
            "punycode-decode" => {
                let mut results = Vec::new();
                for line in text.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let (unicode, res) = idna::domain_to_unicode(trimmed);
                    res.map_err(|e| {
                        ToolError::InvalidInput(format!("IDNA decode error for `{trimmed}`: {e:?}"))
                    })?;
                    results.push(unicode);
                }
                let out = results.join("\n");
                Ok(ToolOutput::with_structured(
                    out,
                    json!({ "mode": mode, "domains": results }),
                ))
            }
            "qp-encode" => {
                let encoded = encode_quoted_printable(text.as_bytes());
                Ok(ToolOutput::with_structured(
                    encoded,
                    json!({ "mode": mode }),
                ))
            }
            "qp-decode" => {
                let decoded = decode_quoted_printable(&text)?;
                let out = String::from_utf8(decoded.clone())
                    .unwrap_or_else(|_| String::from_utf8_lossy(&decoded).into_owned());
                Ok(ToolOutput::with_structured(
                    out,
                    json!({ "mode": mode, "bytes": decoded.len() }),
                ))
            }
            "mime-header-encode-b" => {
                let encoded = format!("=?UTF-8?B?{}?=", STANDARD.encode(text.trim().as_bytes()));
                Ok(ToolOutput::with_structured(
                    encoded,
                    json!({ "mode": mode }),
                ))
            }
            "mime-header-encode-q" => {
                let encoded = encode_rfc2047_q(text.trim().as_bytes());
                Ok(ToolOutput::with_structured(
                    encoded,
                    json!({ "mode": mode }),
                ))
            }
            "mime-header-decode" => {
                let decoded = decode_rfc2047(&text)?;
                Ok(ToolOutput::with_structured(
                    decoded,
                    json!({ "mode": mode }),
                ))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn encode_quoted_printable(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    let mut line_len = 0usize;
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b'\r' {
            continue;
        }
        if b == b'\n' {
            out.push_str("\r\n");
            line_len = 0;
            continue;
        }
        let next_is_eol = bytes.get(idx + 1).is_none_or(|&n| n == b'\n' || n == b'\r');
        let literal_ok =
            ((33..=126).contains(&b) && b != b'=') || ((b == b' ' || b == b'\t') && !next_is_eol);
        let chunk = if literal_ok {
            String::from(b as char)
        } else {
            format!("={b:02X}")
        };
        if line_len + chunk.len() > 75 {
            out.push_str("=\r\n");
            line_len = 0;
        }
        out.push_str(&chunk);
        line_len += chunk.len();
    }
    out
}

fn decode_quoted_printable(input: &str) -> ToolResult<Vec<u8>> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'=' {
            if i + 2 < bytes.len() && bytes[i + 1] == b'\r' && bytes[i + 2] == b'\n' {
                i += 3;
                continue;
            }
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
                continue;
            }
            if i + 2 < bytes.len() {
                let hex_str = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                let val = u8::from_str_radix(hex_str, 16).map_err(|_| {
                    ToolError::InvalidInput(format!("invalid Quoted-Printable escape `={hex_str}`"))
                })?;
                out.push(val);
                i += 3;
                continue;
            }
            return Err(ToolError::InvalidInput(
                "truncated Quoted-Printable `=` escape".to_owned(),
            ));
        }
        out.push(bytes[i]);
        i += 1;
    }
    Ok(out)
}

fn encode_rfc2047_q(bytes: &[u8]) -> String {
    let mut body = String::new();
    for &b in bytes {
        if b == b' ' {
            body.push('_');
        } else if b.is_ascii_alphanumeric() || matches!(b, b'!' | b'*' | b'+' | b'-' | b'/') {
            body.push(b as char);
        } else {
            body.push_str(&format!("={b:02X}"));
        }
    }
    format!("=?UTF-8?Q?{body}?=")
}

fn decode_rfc2047(input: &str) -> ToolResult<String> {
    let mut out = String::new();
    let mut rest = input;
    while let Some(start) = rest.find("=?") {
        let prefix = &rest[..start];
        // Ignore linear whitespace between adjacent encoded words per RFC 2047 §6.2.
        if !out.is_empty() && prefix.chars().all(char::is_whitespace) {
            // drop inter-word whitespace
        } else {
            out.push_str(prefix);
        }
        let after = &rest[start + 2..];
        let Some(end) = after.find("?=") else {
            out.push_str(&rest[start..]);
            return Ok(out);
        };
        let token = &after[..end];
        let parts: Vec<&str> = token.splitn(3, '?').collect();
        if parts.len() != 3 {
            out.push_str(&rest[start..start + 2 + end + 2]);
            rest = &after[end + 2..];
            continue;
        }
        let enc = parts[1].to_ascii_uppercase();
        let payload = parts[2];
        let decoded_bytes = match enc.as_str() {
            "B" => STANDARD.decode(payload).map_err(|e| {
                ToolError::InvalidInput(format!("invalid RFC 2047 Base64 word: {e}"))
            })?,
            "Q" => {
                let with_spaces = payload.replace('_', " ");
                decode_quoted_printable(&with_spaces)?
            }
            other => {
                return Err(ToolError::InvalidInput(format!(
                    "unsupported RFC 2047 encoding `{other}` (expected B or Q)"
                )));
            }
        };
        out.push_str(&String::from_utf8_lossy(&decoded_bytes));
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    Ok(out)
}
