//! Low-level Byte Array, Protobuf Varint/ZigZag, Base45 & Data URI codec (`byte-codec`).

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use base64::Engine as _;
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

const BASE45_ALPHABET: &[u8; 45] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

/// Encodes and decodes Base45 (RFC 9285), Protobuf unsigned/ZigZag varints,
/// C/Rust/Python byte array literals, and `data:` URIs.
pub struct ByteCodecTool;

impl Tool for ByteCodecTool {
    fn id(&self) -> &'static str {
        "byte-codec"
    }

    fn name(&self) -> &'static str {
        "Varint, Base45 & Byte Array Codec"
    }

    fn summary(&self) -> &'static str {
        "Encode/decode Base45 (RFC 9285), Protobuf Varint/ZigZag integers, C/Rust/Python byte arrays, and Data URIs"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["varint", "base45", "byte-array", "data-uri-inspect"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "varint",
            "zigzag",
            "protobuf",
            "base45",
            "bytes",
            "hex",
            "c-array",
            "rust-bytes",
            "data-uri",
            "embedded",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "mode",
            "Codec Mode",
            "Select encoding/decoding operation",
            vec![
                "varint-encode",
                "varint-decode",
                "base45-encode",
                "base45-decode",
                "to-rust-bytes",
                "to-c-array",
                "to-py-bytes",
                "bytes-to-text",
                "data-uri-inspect",
            ],
            "varint-encode",
        )]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        let out_lang = match options.get_str("mode", "varint-encode") {
            "to-rust-bytes" => Some("rust"),
            "to-py-bytes" => Some("python"),
            "data-uri-inspect" => Some("json"),
            _ => None,
        };
        (None, out_lang)
    }

    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match options.get_str("mode", "varint-encode") {
            "to-rust-bytes" => "rs",
            "to-c-array" => "c",
            "to-py-bytes" => "py",
            "data-uri-inspect" => "json",
            _ => "txt",
        }
    }

    fn invert_options(&self, options: &mut ToolOptions) -> bool {
        let next = match options.get_str("mode", "varint-encode") {
            "varint-encode" => Some("varint-decode"),
            "varint-decode" => Some("varint-encode"),
            "base45-encode" => Some("base45-decode"),
            "base45-decode" => Some("base45-encode"),
            _ => None,
        };
        if let Some(m) = next {
            options.insert("mode", crate::OptionValue::Text(m.to_owned()));
            true
        } else {
            false
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("300\n-42\n150000"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let s = raw.trim();
        if s.is_empty() {
            return Err(ToolError::InvalidInput("input is empty".to_owned()));
        }
        let mode = options.get_str("mode", "varint-encode");

        match mode {
            "varint-encode" => {
                let encode_one = |token: &str| -> ToolResult<serde_json::Value> {
                    let signed: i64 = token.parse().map_err(|_| {
                        ToolError::InvalidInput(format!("expected 64-bit integer, got `{token}`"))
                    })?;
                    let unsigned_varint = encode_varint(signed as u64);
                    let zz = zigzag_encode(signed);
                    let zigzag_varint = encode_varint(zz);
                    Ok(json!({
                        "input": signed,
                        "unsigned_varint_hex": hex::encode_upper(&unsigned_varint),
                        "unsigned_varint_bytes": unsigned_varint,
                        "zigzag_u64": zz,
                        "zigzag_varint_hex": hex::encode_upper(&zigzag_varint),
                        "zigzag_varint_bytes": zigzag_varint,
                    }))
                };
                let tokens: Vec<&str> = s
                    .split(['\n', '\r', ','])
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .collect();
                let payload = if tokens.len() <= 1 {
                    encode_one(tokens.first().copied().unwrap_or(s))?
                } else {
                    let mut items = Vec::with_capacity(tokens.len());
                    for tok in tokens {
                        cancel.check()?;
                        items.push(encode_one(tok)?);
                    }
                    serde_json::Value::Array(items)
                };
                let text = serde_json::to_string_pretty(&payload)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, payload))
            }
            "varint-decode" => {
                let bytes = parse_hex_or_byte_list(s)?;
                let (val, consumed) = decode_varint(&bytes)?;
                let zz_signed = zigzag_decode(val);
                let payload = json!({
                    "bytes_consumed": consumed,
                    "remaining_bytes": bytes.len().saturating_sub(consumed),
                    "unsigned_u64": val,
                    "signed_i64_twos_complement": val as i64,
                    "zigzag_sint64": zz_signed,
                });
                let text = serde_json::to_string_pretty(&payload)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, payload))
            }
            "base45-encode" => {
                let encoded = base45_encode(raw.as_bytes());
                Ok(ToolOutput::text(encoded))
            }
            "base45-decode" => {
                let decoded = base45_decode(s)?;
                match String::from_utf8(decoded.clone()) {
                    Ok(txt) => Ok(ToolOutput::text(txt)),
                    Err(_) => Ok(ToolOutput::text(hex::encode(decoded))),
                }
            }
            "to-rust-bytes" => {
                let bytes = raw.as_bytes();
                let elems: Vec<String> = bytes.iter().map(|b| format!("0x{b:02X}")).collect();
                let out = format!(
                    "const DATA: [u8; {}] = [{}];",
                    bytes.len(),
                    elems.join(", ")
                );
                Ok(ToolOutput::text(out))
            }
            "to-c-array" => {
                let bytes = raw.as_bytes();
                let elems: Vec<String> = bytes.iter().map(|b| format!("0x{b:02X}")).collect();
                let out = format!(
                    "const uint8_t data[{}] = {{ {} }};",
                    bytes.len(),
                    elems.join(", ")
                );
                Ok(ToolOutput::text(out))
            }
            "to-py-bytes" => {
                let escaped: String = raw
                    .as_bytes()
                    .iter()
                    .map(|b| format!("\\x{b:02x}"))
                    .collect();
                Ok(ToolOutput::text(format!("b\"{escaped}\"")))
            }
            "bytes-to-text" => {
                let bytes = parse_hex_or_byte_list(s)?;
                let utf8 = String::from_utf8_lossy(&bytes).into_owned();
                let payload = json!({
                    "byte_len": bytes.len(),
                    "hex": hex::encode(&bytes),
                    "utf8": utf8,
                });
                Ok(ToolOutput::with_structured(utf8, payload))
            }
            "data-uri-inspect" => inspect_data_uri(s),
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn zigzag_encode(n: i64) -> u64 {
    ((n << 1) ^ (n >> 63)) as u64
}

fn zigzag_decode(n: u64) -> i64 {
    ((n >> 1) as i64) ^ (-((n & 1) as i64))
}

fn encode_varint(mut v: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(10);
    loop {
        let mut byte = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if v == 0 {
            break;
        }
    }
    out
}

fn decode_varint(bytes: &[u8]) -> ToolResult<(u64, usize)> {
    let mut result = 0u64;
    let mut shift = 0u32;
    for (i, &b) in bytes.iter().enumerate() {
        if shift >= 64 {
            return Err(ToolError::InvalidInput(
                "varint overflow: exceeded 64 bits".into(),
            ));
        }
        result |= ((b & 0x7f) as u64) << shift;
        if (b & 0x80) == 0 {
            return Ok((result, i + 1));
        }
        shift += 7;
    }
    Err(ToolError::InvalidInput(
        "truncated varint: MSB continuation bit remained set".into(),
    ))
}

fn base45_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity((input.len() * 3).div_ceil(2));
    for chunk in input.chunks(2) {
        if chunk.len() == 2 {
            let x = (chunk[0] as u32) * 256 + (chunk[1] as u32);
            let e = x / (45 * 45);
            let rem = x % (45 * 45);
            let d = rem / 45;
            let c = rem % 45;
            out.push(BASE45_ALPHABET[c as usize] as char);
            out.push(BASE45_ALPHABET[d as usize] as char);
            out.push(BASE45_ALPHABET[e as usize] as char);
        } else {
            let x = chunk[0] as u32;
            let d = x / 45;
            let c = x % 45;
            out.push(BASE45_ALPHABET[c as usize] as char);
            out.push(BASE45_ALPHABET[d as usize] as char);
        }
    }
    out
}

fn base45_decode(input: &str) -> ToolResult<Vec<u8>> {
    let mut vals = Vec::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_whitespace() && b != b' ' {
            continue;
        }
        let pos = BASE45_ALPHABET
            .iter()
            .position(|&c| c == b)
            .ok_or_else(|| {
                ToolError::InvalidInput(format!("invalid Base45 character `{}`", b as char))
            })?;
        vals.push(pos as u32);
    }
    if vals.len() % 3 == 1 {
        return Err(ToolError::InvalidInput(
            "invalid Base45 length (cannot be 1 mod 3)".into(),
        ));
    }
    let mut out = Vec::new();
    for chunk in vals.chunks(3) {
        if chunk.len() == 3 {
            let x = chunk[0] + chunk[1] * 45 + chunk[2] * 45 * 45;
            if x > 65535 {
                return Err(ToolError::InvalidInput("Base45 triplet overflow".into()));
            }
            out.push((x >> 8) as u8);
            out.push((x & 0xff) as u8);
        } else {
            let x = chunk[0] + chunk[1] * 45;
            if x > 255 {
                return Err(ToolError::InvalidInput("Base45 pair overflow".into()));
            }
            out.push(x as u8);
        }
    }
    Ok(out)
}

fn parse_hex_or_byte_list(s: &str) -> ToolResult<Vec<u8>> {
    // Handle \xHH escaped string literals like b"\x46\x65\x72"
    if s.contains("\\x") {
        let mut out = Vec::new();
        let bytes = s.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'\\' && i + 3 < bytes.len() && bytes[i + 1] == b'x' {
                let pair = std::str::from_utf8(&bytes[i + 2..i + 4]).unwrap_or("");
                let b = u8::from_str_radix(pair, 16).map_err(|_| {
                    ToolError::InvalidInput(format!("invalid \\x escape `\\x{pair}`"))
                })?;
                out.push(b);
                i += 4;
            } else {
                i += 1;
            }
        }
        if !out.is_empty() {
            return Ok(out);
        }
    }

    // Strip leading Rust/C/JS declaration prefix such as `const DATA: [u8; 6] = [0x46, ...];`
    let list_slice = if let Some((_, rhs)) = s.split_once('=') {
        rhs.trim()
    } else {
        s
    };

    // Handle comma/space-separated 0xHH or decimal byte lists (e.g. `[0x46, 0x65]` or `70, 101`)
    if list_slice.contains(',')
        || list_slice.contains("0x")
        || list_slice.contains("0X")
        || list_slice.contains(' ')
    {
        let cleaned = list_slice.replace(['[', ']', '{', '}', ';', '(', ')'], " ");
        let mut out = Vec::new();
        for tok in cleaned.split(|c: char| c == ',' || c.is_whitespace()) {
            let t = tok.trim();
            if t.is_empty()
                || t == "const"
                || t == "uint8_t"
                || t == "let"
                || t.ends_with(':')
                || t.contains('=')
            {
                continue;
            }
            let val = if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                u8::from_str_radix(h, 16)
                    .map_err(|_| ToolError::InvalidInput(format!("invalid hex byte `{t}`")))?
            } else if t.len() == 2 && t.bytes().all(|b| b.is_ascii_hexdigit()) && !s.contains(',') {
                u8::from_str_radix(t, 16)
                    .map_err(|_| ToolError::InvalidInput(format!("invalid hex byte `{t}`")))?
            } else {
                t.parse::<u8>()
                    .map_err(|_| ToolError::InvalidInput(format!("invalid byte value `{t}`")))?
            };
            out.push(val);
        }
        if !out.is_empty() {
            return Ok(out);
        }
    }

    // Plain contiguous hex string
    let clean: String = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ':')
        .collect();
    hex::decode(&clean).map_err(|e| ToolError::InvalidInput(format!("invalid hex/byte input: {e}")))
}

fn inspect_data_uri(s: &str) -> ToolResult<ToolOutput> {
    let rest = s
        .strip_prefix("data:")
        .ok_or_else(|| ToolError::InvalidInput("expected a `data:...` URI".into()))?;
    let (meta, payload) = rest
        .split_once(',')
        .ok_or_else(|| ToolError::InvalidInput("missing `,` separator in Data URI".into()))?;
    let mut parts = meta.split(';');
    let mime = parts.next().unwrap_or("").trim();
    let effective_mime = if mime.is_empty() { "text/plain" } else { mime };
    let params: Vec<&str> = parts.map(str::trim).filter(|p| !p.is_empty()).collect();
    let is_base64 = params.iter().any(|p| p.eq_ignore_ascii_case("base64"));

    let decoded_bytes = if is_base64 {
        let compact: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
        STANDARD
            .decode(&compact)
            .or_else(|_| STANDARD_NO_PAD.decode(&compact))
            .map_err(|e| ToolError::InvalidInput(format!("invalid Data URI Base64: {e}")))?
    } else {
        urlencoding::decode(payload)
            .map(|c| c.as_bytes().to_vec())
            .unwrap_or_else(|_| payload.as_bytes().to_vec())
    };

    let utf8_preview = std::str::from_utf8(&decoded_bytes)
        .ok()
        .map(|txt| txt.chars().take(240).collect::<String>());

    let info = json!({
        "mime_type": effective_mime,
        "parameters": params,
        "base64": is_base64,
        "encoded_chars": payload.len(),
        "decoded_bytes": decoded_bytes.len(),
        "utf8_preview": utf8_preview,
        "hex_prefix": hex::encode_upper(&decoded_bytes[..decoded_bytes.len().min(32)]),
    });
    let text =
        serde_json::to_string_pretty(&info).map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(text, info))
}
