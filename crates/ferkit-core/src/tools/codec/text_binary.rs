//! Binary, Decimal ASCII, Canonical Hexdump, and Endianness Swapper (`text-binary`).

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Converts text/files to binary bits, decimal ASCII codes, canonical hexdump (`xxd`/`hexdump -C`),
/// decodes binary/decimal back to text, or swaps byte endianness on hex input.
pub struct TextBinaryTool;

impl Tool for TextBinaryTool {
    fn id(&self) -> &'static str {
        "text-binary"
    }

    fn name(&self) -> &'static str {
        "Text / Binary / Hexdump / Endian"
    }

    fn summary(&self) -> &'static str {
        "Convert between text, 8-bit binary, decimal ASCII, canonical hexdump, or swap hex endianness"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["binary", "hexdump", "xxd", "ascii-codes", "endian"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "binary",
            "bits",
            "ascii",
            "decimal",
            "hexdump",
            "xxd",
            "endian",
            "bytes",
            "little-endian",
            "big-endian",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Conversion or inspection operation",
                vec![
                    "to-binary",
                    "from-binary",
                    "to-decimal",
                    "from-decimal",
                    "hexdump",
                    "swap-endian-16",
                    "swap-endian-32",
                    "swap-endian-64",
                ],
                "hexdump",
            ),
            OptionSpec::select_opt(
                "separator",
                "Byte Separator",
                "Delimiter between bytes in binary / decimal output",
                vec!["space", "none", "comma", "newline"],
                "space",
            ),
            OptionSpec::int_opt(
                "width",
                "Hexdump Width",
                "Bytes per line in canonical hexdump",
                16,
                Some(8),
                Some(32),
            ),
        ]
    }

    fn invert_options(&self, options: &mut ToolOptions) -> bool {
        let next = match options.get_str("mode", "hexdump") {
            "to-binary" => Some("from-binary"),
            "from-binary" => Some("to-binary"),
            "to-decimal" => Some("from-decimal"),
            "from-decimal" => Some("to-decimal"),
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
        Some(ToolSample::single("FerKit!"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let mode = options.get_str("mode", "hexdump");
        let sep = match options.get_str("separator", "space") {
            "space" => " ",
            "none" => "",
            "comma" => ", ",
            "newline" => "\n",
            other => {
                return Err(ToolError::InvalidOption {
                    key: "separator".to_owned(),
                    reason: format!("unsupported separator `{other}`"),
                });
            }
        };
        let width = options.get_i64("width", 16).clamp(8, 32) as usize;

        match mode {
            "to-binary" => {
                let bytes = input.try_to_bytes()?;
                let parts: Vec<String> = bytes.iter().map(|b| format!("{b:08b}")).collect();
                Ok(ToolOutput::with_structured(
                    parts.join(sep),
                    json!({ "mode": mode, "bytes": bytes.len(), "bits": bytes.len() * 8 }),
                ))
            }
            "from-binary" => {
                let text = input.try_to_text()?;
                let bytes = parse_binary_bytes(&text)?;
                let out = String::from_utf8(bytes.clone()).unwrap_or_else(|_| {
                    format!(
                        "/* Binary ({} bytes) */\n{}",
                        bytes.len(),
                        hex::encode(&bytes)
                    )
                });
                Ok(ToolOutput::with_structured(
                    out,
                    json!({ "mode": mode, "bytes": bytes.len(), "hex": hex::encode(&bytes) }),
                ))
            }
            "to-decimal" => {
                let bytes = input.try_to_bytes()?;
                let parts: Vec<String> = bytes.iter().map(|b| b.to_string()).collect();
                Ok(ToolOutput::with_structured(
                    parts.join(sep),
                    json!({ "mode": mode, "bytes": bytes.len() }),
                ))
            }
            "from-decimal" => {
                let text = input.try_to_text()?;
                let mut bytes = Vec::new();
                for token in text.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
                    if token.is_empty() {
                        continue;
                    }
                    let val: u8 = token.parse().map_err(|_| {
                        ToolError::InvalidInput(format!(
                            "invalid decimal byte `{token}` (expected 0..=255)"
                        ))
                    })?;
                    bytes.push(val);
                }
                let out = String::from_utf8(bytes.clone()).unwrap_or_else(|_| {
                    format!(
                        "/* Binary ({} bytes) */\n{}",
                        bytes.len(),
                        hex::encode(&bytes)
                    )
                });
                Ok(ToolOutput::with_structured(
                    out,
                    json!({ "mode": mode, "bytes": bytes.len(), "hex": hex::encode(&bytes) }),
                ))
            }
            "hexdump" => {
                let bytes = input.try_to_bytes()?;
                let dump = format_hexdump(&bytes, width, cancel)?;
                Ok(ToolOutput::with_structured(
                    dump,
                    json!({ "mode": mode, "bytes": bytes.len(), "width": width }),
                ))
            }
            "swap-endian-16" => swap_endian(input, 2),
            "swap-endian-32" => swap_endian(input, 4),
            "swap-endian-64" => swap_endian(input, 8),
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn parse_binary_bytes(raw: &str) -> ToolResult<Vec<u8>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let has_delims = trimmed
        .chars()
        .any(|c| c.is_whitespace() || c == ',' || c == '_');
    if has_delims {
        let mut out = Vec::new();
        for tok in trimmed.split(|c: char| c.is_whitespace() || c == ',') {
            let clean = tok
                .trim()
                .trim_start_matches("0b")
                .trim_start_matches("0B")
                .replace('_', "");
            if clean.is_empty() {
                continue;
            }
            if clean.len() > 8 || !clean.bytes().all(|b| b == b'0' || b == b'1') {
                return Err(ToolError::InvalidInput(format!(
                    "invalid binary byte token `{tok}`"
                )));
            }
            let val = u8::from_str_radix(&clean, 2).map_err(|e| {
                ToolError::InvalidInput(format!("invalid binary token `{tok}`: {e}"))
            })?;
            out.push(val);
        }
        Ok(out)
    } else {
        let clean = trimmed.trim_start_matches("0b").trim_start_matches("0B");
        if !clean.len().is_multiple_of(8) || !clean.bytes().all(|b| b == b'0' || b == b'1') {
            return Err(ToolError::InvalidInput(
                "contiguous binary input must consist of 8-bit groups of 0/1".to_owned(),
            ));
        }
        let mut out = Vec::with_capacity(clean.len() / 8);
        for chunk in clean.as_bytes().chunks(8) {
            let s = std::str::from_utf8(chunk).unwrap_or("");
            let val = u8::from_str_radix(s, 2)
                .map_err(|e| ToolError::InvalidInput(format!("binary decode error: {e}")))?;
            out.push(val);
        }
        Ok(out)
    }
}

fn format_hexdump(bytes: &[u8], width: usize, cancel: &CancellationToken) -> ToolResult<String> {
    if bytes.is_empty() {
        return Ok("(empty input — 0 bytes)".to_owned());
    }
    let max_display = 65_536usize;
    let truncated = bytes.len() > max_display;
    let slice = &bytes[..bytes.len().min(max_display)];

    let mut out = String::new();
    for (row_idx, chunk) in slice.chunks(width).enumerate() {
        if row_idx % 256 == 0 {
            cancel.check()?;
        }
        let offset = row_idx * width;
        out.push_str(&format!("{offset:08x}  "));
        for i in 0..width {
            if i < chunk.len() {
                out.push_str(&format!("{:02x} ", chunk[i]));
            } else {
                out.push_str("   ");
            }
            if width >= 16 && i + 1 == width / 2 {
                out.push(' ');
            }
        }
        out.push_str(" |");
        for &b in chunk {
            if (0x20..=0x7e).contains(&b) {
                out.push(b as char);
            } else {
                out.push('.');
            }
        }
        out.push_str("|\n");
    }
    out.push_str(&format!("{:08x}", slice.len()));
    if truncated {
        out.push_str(&format!(
            "\n/* truncated: showing first {max_display} of {} bytes */",
            bytes.len()
        ));
    }
    Ok(out)
}

fn swap_endian(input: &ToolInput, word_size: usize) -> ToolResult<ToolOutput> {
    let raw = input.try_to_text()?;
    let cleaned: String = raw
        .trim()
        .strip_prefix("0x")
        .or_else(|| raw.trim().strip_prefix("0X"))
        .unwrap_or(raw.trim())
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '_' && *c != ':')
        .collect();
    let bytes = hex::decode(&cleaned)
        .map_err(|e| ToolError::InvalidInput(format!("invalid hex input for endian swap: {e}")))?;
    if bytes.is_empty() || bytes.len() % word_size != 0 {
        return Err(ToolError::InvalidInput(format!(
            "hex byte length ({}) must be a non-zero multiple of {word_size} bytes",
            bytes.len()
        )));
    }
    let mut swapped = Vec::with_capacity(bytes.len());
    for chunk in bytes.chunks_exact(word_size) {
        swapped.extend(chunk.iter().rev().copied());
    }
    let hex_out = hex::encode(&swapped);
    let spaced = swapped
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ");
    Ok(ToolOutput::with_structured(
        hex_out.clone(),
        json!({
            "word_bits": word_size * 8,
            "original_hex": hex::encode(&bytes),
            "swapped_hex": hex_out,
            "spaced": spaced,
        }),
    ))
}
