//! Multi-base binary & text encoder/decoder (`base-codec`):
//! Base32 (RFC 4648), Base32Hex, Base58 (Bitcoin), Base58Check, Base62, Base85/Ascii85, Bech32/Bech32m.

use bech32::{Bech32, Bech32m, Hrp};
use data_encoding::{BASE32, BASE32HEX, BASE32HEX_NOPAD, BASE32_NOPAD};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

const BASE62_ALPHABET: &[u8; 62] =
    b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// Encodes and decodes Base32, Base32Hex, Base58, Base58Check, Base62, Base85/Ascii85, and Bech32.
pub struct BaseCodecTool;

impl Tool for BaseCodecTool {
    fn id(&self) -> &'static str {
        "base-codec"
    }

    fn name(&self) -> &'static str {
        "Base32 / Base58 / Base62 / Base85 / Bech32"
    }

    fn summary(&self) -> &'static str {
        "Encode or decode Base32, Base32Hex, Base58, Base58Check, Base62, Ascii85/Base85, and Bech32"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["base32", "base58", "base62", "base85", "ascii85", "bech32"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "base32",
            "base32hex",
            "base58",
            "base58check",
            "base62",
            "base85",
            "ascii85",
            "bech32",
            "bech32m",
            "bitcoin",
            "encode",
            "decode",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "encoding",
                "Encoding",
                "Target radix / encoding format",
                vec![
                    "base32",
                    "base32hex",
                    "base58",
                    "base58check",
                    "base62",
                    "ascii85",
                    "bech32",
                    "bech32m",
                ],
                "base58",
            ),
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Encode bytes to text or decode text back to bytes",
                vec!["encode", "decode"],
                "encode",
            ),
            OptionSpec::bool_opt(
                "padding",
                "Padding",
                "Include `=` padding (Base32 / Base32Hex) or `<~ ... ~>` delimiters (Ascii85)",
                true,
            ),
            OptionSpec::text_opt(
                "bech32_hrp",
                "Bech32 HRP",
                "Human-readable prefix when encoding Bech32 (e.g. `bc`, `tb`, `npub`)",
                "bc",
            )
            .as_compact(),
            OptionSpec::select_opt(
                "decode_output",
                "Decode Output",
                "Format for decoded bytes",
                vec!["utf8", "hex"],
                "utf8",
            ),
        ]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("FerKit offline toolbox"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let encoding = options.get_str("encoding", "base58");
        let mode = options.get_str("mode", "encode");
        let padding = options.get_bool("padding", true);
        let bech32_hrp = options.get_str("bech32_hrp", "bc");
        let decode_output = options.get_str("decode_output", "utf8");

        match mode {
            "encode" => {
                let bytes = input.try_to_bytes()?;
                cancel.check()?;
                let encoded = match encoding {
                    "base32" => {
                        if padding {
                            BASE32.encode(&bytes)
                        } else {
                            BASE32_NOPAD.encode(&bytes)
                        }
                    }
                    "base32hex" => {
                        if padding {
                            BASE32HEX.encode(&bytes)
                        } else {
                            BASE32HEX_NOPAD.encode(&bytes)
                        }
                    }
                    "base58" => bs58::encode(&bytes).into_string(),
                    "base58check" => {
                        let checksum = double_sha256_checksum(&bytes);
                        let mut with_chk = Vec::with_capacity(bytes.len() + 4);
                        with_chk.extend_from_slice(&bytes);
                        with_chk.extend_from_slice(&checksum);
                        bs58::encode(&with_chk).into_string()
                    }
                    "base62" => encode_base_n(&bytes, BASE62_ALPHABET),
                    "ascii85" => encode_ascii85(&bytes, padding),
                    "bech32" => encode_bech32(bech32_hrp, &bytes, false)?,
                    "bech32m" => encode_bech32(bech32_hrp, &bytes, true)?,
                    other => {
                        return Err(ToolError::InvalidOption {
                            key: "encoding".to_owned(),
                            reason: format!("unsupported encoding `{other}`"),
                        });
                    }
                };
                Ok(ToolOutput::with_structured(
                    encoded,
                    json!({
                        "encoding": encoding,
                        "mode": "encode",
                        "input_bytes": bytes.len(),
                    }),
                ))
            }
            "decode" => {
                let raw = input.try_to_text()?;
                let trimmed = raw.trim();
                cancel.check()?;
                let (decoded, extra_hrp) = match encoding {
                    "base32" => (decode_base32(trimmed, false)?, None),
                    "base32hex" => (decode_base32(trimmed, true)?, None),
                    "base58" => (decode_base58(trimmed, "Base58")?, None),
                    "base58check" => {
                        let raw_bytes = decode_base58(trimmed, "Base58Check")?;
                        if raw_bytes.len() < 4 {
                            return Err(ToolError::InvalidInput(
                                "Base58Check payload must be at least 4 bytes".to_owned(),
                            ));
                        }
                        let (payload, chk) = raw_bytes.split_at(raw_bytes.len() - 4);
                        let expected = double_sha256_checksum(payload);
                        if chk != expected {
                            return Err(ToolError::InvalidInput(
                                "Base58Check checksum mismatch".to_owned(),
                            ));
                        }
                        (payload.to_vec(), None)
                    }
                    "base62" => (decode_base_n(trimmed, BASE62_ALPHABET, "Base62")?, None),
                    "ascii85" => (decode_ascii85(trimmed)?, None),
                    "bech32" | "bech32m" => {
                        let (hrp, bytes) = decode_bech32(trimmed)?;
                        (bytes, Some(hrp))
                    }
                    other => {
                        return Err(ToolError::InvalidOption {
                            key: "encoding".to_owned(),
                            reason: format!("unsupported encoding `{other}`"),
                        });
                    }
                };

                let text = match decode_output {
                    "hex" => hex::encode(&decoded),
                    "utf8" => String::from_utf8(decoded.clone()).unwrap_or_else(|_| {
                        format!(
                            "/* Non-UTF-8 binary payload ({} bytes) */\nhex: {}",
                            decoded.len(),
                            hex::encode(&decoded)
                        )
                    }),
                    other => {
                        return Err(ToolError::InvalidOption {
                            key: "decode_output".to_owned(),
                            reason: format!("unsupported decode_output `{other}`"),
                        });
                    }
                };

                let mut meta = json!({
                    "encoding": encoding,
                    "mode": "decode",
                    "decoded_bytes": decoded.len(),
                    "hex": hex::encode(&decoded),
                });
                if let Some(hrp) = extra_hrp {
                    meta["bech32_hrp"] = json!(hrp);
                }
                Ok(ToolOutput::with_structured(text, meta))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn double_sha256_checksum(data: &[u8]) -> [u8; 4] {
    let first = Sha256::digest(data);
    let second = Sha256::digest(first);
    [second[0], second[1], second[2], second[3]]
}

fn decode_base32(input: &str, hex_variant: bool) -> ToolResult<Vec<u8>> {
    let cleaned: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let no_pad = cleaned.trim_end_matches('=');
    let spec = if hex_variant {
        BASE32HEX_NOPAD
    } else {
        BASE32_NOPAD
    };
    spec.decode(no_pad.as_bytes())
        .map_err(|e| ToolError::InvalidInput(format!("invalid Base32 input: {e}")))
}

fn decode_base58(input: &str, label: &str) -> ToolResult<Vec<u8>> {
    let cleaned: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }
    bs58::decode(cleaned.as_bytes())
        .into_vec()
        .map_err(|e| ToolError::InvalidInput(format!("invalid {label} input: {e}")))
}

fn encode_base_n(input: &[u8], alphabet: &[u8]) -> String {
    if input.is_empty() {
        return String::new();
    }
    let base = alphabet.len() as u32;
    let leading_zeros = input.iter().take_while(|&&b| b == 0).count();
    let mut digits: Vec<u8> = Vec::new();
    for &byte in input {
        let mut carry = u32::from(byte);
        for d in &mut digits {
            let val = (u32::from(*d) << 8) + carry;
            *d = (val % base) as u8;
            carry = val / base;
        }
        while carry > 0 {
            digits.push((carry % base) as u8);
            carry /= base;
        }
    }
    let mut out = String::with_capacity(leading_zeros + digits.len());
    for _ in 0..leading_zeros {
        out.push(alphabet[0] as char);
    }
    for &d in digits.iter().rev() {
        out.push(alphabet[d as usize] as char);
    }
    out
}

fn decode_base_n(input: &str, alphabet: &[u8], label: &str) -> ToolResult<Vec<u8>> {
    let cleaned: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }
    let base = alphabet.len() as u32;
    let mut rev_map = [255u8; 128];
    for (idx, &ch) in alphabet.iter().enumerate() {
        rev_map[ch as usize] = idx as u8;
    }

    let leading_zeros = cleaned.bytes().take_while(|&b| b == alphabet[0]).count();
    let mut bytes: Vec<u8> = Vec::new();
    for ch in cleaned.bytes() {
        let val = if (ch as usize) < 128 {
            rev_map[ch as usize]
        } else {
            255
        };
        if val == 255 {
            return Err(ToolError::InvalidInput(format!(
                "invalid {label} character `{}`",
                ch as char
            )));
        }
        let mut carry = u32::from(val);
        for b in &mut bytes {
            let acc = u32::from(*b) * base + carry;
            *b = (acc & 0xff) as u8;
            carry = acc >> 8;
        }
        while carry > 0 {
            bytes.push((carry & 0xff) as u8);
            carry >>= 8;
        }
    }
    let mut out = vec![0u8; leading_zeros];
    out.extend(bytes.into_iter().rev());
    Ok(out)
}

fn encode_ascii85(input: &[u8], wrap: bool) -> String {
    let mut out = String::new();
    if wrap {
        out.push_str("<~");
    }
    for chunk in input.chunks(4) {
        if chunk.len() == 4 && chunk == [0, 0, 0, 0] {
            out.push('z');
            continue;
        }
        let mut buf = [0u8; 4];
        buf[..chunk.len()].copy_from_slice(chunk);
        let mut val = u32::from_be_bytes(buf);
        let mut chars = [0u8; 5];
        for i in (0..5).rev() {
            chars[i] = (val % 85) as u8 + 33;
            val /= 85;
        }
        for &ch in &chars[..chunk.len() + 1] {
            out.push(ch as char);
        }
    }
    if wrap {
        out.push_str("~>");
    }
    out
}

fn decode_ascii85(input: &str) -> ToolResult<Vec<u8>> {
    let mut s = input.trim();
    if let Some(rest) = s.strip_prefix("<~") {
        s = rest;
    }
    if let Some(rest) = s.strip_suffix("~>") {
        s = rest;
    }

    let mut out = Vec::new();
    let mut group: Vec<u8> = Vec::with_capacity(5);
    for ch in s.bytes() {
        if ch.is_ascii_whitespace() {
            continue;
        }
        if ch == b'z' {
            if !group.is_empty() {
                return Err(ToolError::InvalidInput(
                    "Ascii85 `z` shortcut cannot appear inside a 5-char group".to_owned(),
                ));
            }
            out.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        if !(33..=117).contains(&ch) {
            return Err(ToolError::InvalidInput(format!(
                "invalid Ascii85 byte `{}` (expected '!'..'u')",
                ch as char
            )));
        }
        group.push(ch - 33);
        if group.len() == 5 {
            let val = ascii85_group_to_u32(&group)?;
            out.extend_from_slice(&val.to_be_bytes());
            group.clear();
        }
    }
    if !group.is_empty() {
        if group.len() == 1 {
            return Err(ToolError::InvalidInput(
                "truncated Ascii85 trailing group (1 character)".to_owned(),
            ));
        }
        let orig_len = group.len();
        while group.len() < 5 {
            group.push(84); // 'u' padding
        }
        let val = ascii85_group_to_u32(&group)?;
        let bytes = val.to_be_bytes();
        out.extend_from_slice(&bytes[..orig_len - 1]);
    }
    Ok(out)
}

fn ascii85_group_to_u32(group: &[u8]) -> ToolResult<u32> {
    let mut acc: u64 = 0;
    for &d in group {
        acc = acc * 85 + u64::from(d);
    }
    u32::try_from(acc)
        .map_err(|_| ToolError::InvalidInput("Ascii85 5-char group overflows u32".to_owned()))
}

fn encode_bech32(hrp: &str, data: &[u8], bech32m: bool) -> ToolResult<String> {
    let hrp_lower = hrp.trim().to_ascii_lowercase();
    let parsed_hrp = Hrp::parse(&hrp_lower).map_err(|e| ToolError::InvalidOption {
        key: "bech32_hrp".to_owned(),
        reason: format!("invalid Bech32 HRP (expected 1..=83 printable ASCII chars): {e}"),
    })?;
    if bech32m {
        bech32::encode::<Bech32m>(parsed_hrp, data)
            .map_err(|e| ToolError::InvalidInput(format!("Bech32m encode error: {e}")))
    } else {
        bech32::encode::<Bech32>(parsed_hrp, data)
            .map_err(|e| ToolError::InvalidInput(format!("Bech32 encode error: {e}")))
    }
}

fn decode_bech32(input: &str) -> ToolResult<(String, Vec<u8>)> {
    let (hrp, bytes) = bech32::decode(input)
        .map_err(|e| ToolError::InvalidInput(format!("invalid Bech32 input: {e}")))?;
    Ok((hrp.to_string().to_ascii_lowercase(), bytes))
}
