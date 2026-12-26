//! Binary serialization codecs (`binary-codec`: MessagePack / CBOR / Protobuf Wire).

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use serde_json::{json, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};
use crate::tools::util::{decode_hex_clean, hex_bytes};

/// Converts JSON <-> MessagePack or CBOR, and decodes raw Protobuf wire-format frames.
pub struct BinaryCodecTool;

impl Tool for BinaryCodecTool {
    fn id(&self) -> &'static str {
        "binary-codec"
    }

    fn name(&self) -> &'static str {
        "MsgPack / CBOR / Protobuf Codec"
    }

    fn summary(&self) -> &'static str {
        "Convert JSON <-> MessagePack or CBOR, and decode raw Protobuf wire-format frames without .proto files"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["msgpack", "cbor", "protobuf", "proto-wire"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "msgpack",
            "messagepack",
            "cbor",
            "protobuf",
            "grpc",
            "wire",
            "binary",
            "hex",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "format",
                "Binary Format",
                "Serialization protocol (`protobuf-wire` performs schema-less tag/wire inspection)",
                vec!["msgpack", "cbor", "protobuf-wire"],
                "msgpack",
            ),
            OptionSpec::select_opt(
                "direction",
                "Direction",
                "Encode JSON into binary or decode hex/base64 binary payload into JSON",
                vec!["json-to-binary", "binary-to-json"],
                "json-to-binary",
            ),
            OptionSpec::select_opt(
                "encoding",
                "Binary Representation",
                "Textual representation for binary bytes",
                vec!["hex", "base64"],
                "hex",
            ),
        ]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        if options.get_str("format", "msgpack") == "protobuf-wire"
            || options.get_str("direction", "json-to-binary") == "binary-to-json"
        {
            (None, Some("json"))
        } else {
            (Some("json"), None)
        }
    }

    fn invert_options(&self, options: &mut ToolOptions) -> bool {
        let next = match options.get_str("direction", "json-to-binary") {
            "json-to-binary" => Some("binary-to-json"),
            "binary-to-json" => Some("json-to-binary"),
            _ => None,
        };
        if let Some(d) = next {
            options.insert("direction", crate::OptionValue::Text(d.to_owned()));
            true
        } else {
            false
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            r#"{"event":"order.paid","order_id":"ord_9001","amount_cents":2999,"ok":true}"#,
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
        if trimmed.is_empty() {
            return Err(ToolError::InvalidInput("input payload is empty".to_owned()));
        }

        let format = options.get_str("format", "msgpack");
        let direction = options.get_str("direction", "json-to-binary");
        let encoding = options.get_str("encoding", "hex");

        if format == "protobuf-wire" {
            let bytes = decode_binary_text(trimmed, encoding)?;
            let fields = decode_protobuf_wire(&bytes, 0, cancel)?;
            let structured = json!({
                "protocol": "protobuf-wire",
                "byte_length": bytes.len(),
                "field_count": fields.len(),
                "fields": fields,
            });
            let pretty = serde_json::to_string_pretty(&structured)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            return Ok(ToolOutput::with_structured(pretty, structured));
        }

        match direction {
            "json-to-binary" => {
                let json_val: Value = serde_json::from_str(trimmed)
                    .map_err(|e| ToolError::InvalidInput(format!("invalid JSON input: {e}")))?;

                let binary_bytes = match format {
                    "msgpack" => rmp_serde::to_vec_named(&json_val).map_err(|e| {
                        ToolError::Execution(format!("MessagePack encode failed: {e}"))
                    })?,
                    "cbor" => {
                        let mut buf = Vec::new();
                        ciborium::into_writer(&json_val, &mut buf).map_err(|e| {
                            ToolError::Execution(format!("CBOR encode failed: {e}"))
                        })?;
                        buf
                    }
                    other => {
                        return Err(ToolError::InvalidOption {
                            key: "format".to_owned(),
                            reason: format!("unsupported binary format `{other}`"),
                        });
                    }
                };

                let encoded = match encoding {
                    "hex" => hex_bytes(&binary_bytes),
                    "base64" => STANDARD.encode(&binary_bytes),
                    other => {
                        return Err(ToolError::InvalidOption {
                            key: "encoding".to_owned(),
                            reason: format!("unsupported encoding `{other}`"),
                        });
                    }
                };

                let structured = json!({
                    "format": format,
                    "direction": "json-to-binary",
                    "encoding": encoding,
                    "json_bytes": trimmed.len(),
                    "binary_bytes": binary_bytes.len(),
                    "payload": encoded,
                });
                Ok(ToolOutput::with_structured(encoded, structured))
            }
            "binary-to-json" => {
                let bytes = decode_binary_text(trimmed, encoding)?;
                let decoded_val: Value = match format {
                    "msgpack" => rmp_serde::from_slice(&bytes).map_err(|e| {
                        ToolError::InvalidInput(format!("MessagePack decode failed: {e}"))
                    })?,
                    "cbor" => ciborium::from_reader(bytes.as_slice())
                        .map_err(|e| ToolError::InvalidInput(format!("CBOR decode failed: {e}")))?,
                    other => {
                        return Err(ToolError::InvalidOption {
                            key: "format".to_owned(),
                            reason: format!("unsupported binary format `{other}`"),
                        });
                    }
                };
                let pretty = serde_json::to_string_pretty(&decoded_val)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(pretty, decoded_val))
            }
            other => Err(ToolError::InvalidOption {
                key: "direction".to_owned(),
                reason: format!("unsupported direction `{other}`"),
            }),
        }
    }
}

fn decode_binary_text(raw: &str, preferred_encoding: &str) -> ToolResult<Vec<u8>> {
    match preferred_encoding {
        "base64" => {
            let compact: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
            STANDARD
                .decode(&compact)
                .or_else(|_| URL_SAFE_NO_PAD.decode(compact.trim_end_matches('=')))
                .or_else(|_| decode_hex_clean(raw))
                .map_err(|e| {
                    ToolError::InvalidInput(format!("expected valid Base64 or Hex bytes: {e}"))
                })
        }
        "hex" => decode_hex_clean(raw)
            .or_else(|_| {
                let compact: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
                STANDARD
                    .decode(&compact)
                    .or_else(|_| URL_SAFE_NO_PAD.decode(compact.trim_end_matches('=')))
            })
            .map_err(|e| {
                ToolError::InvalidInput(format!("expected valid Hex or Base64 bytes: {e}"))
            }),
        other => Err(ToolError::InvalidOption {
            key: "encoding".to_owned(),
            reason: format!("unsupported encoding `{other}`"),
        }),
    }
}

fn read_varint(buf: &[u8], pos: &mut usize) -> ToolResult<u64> {
    let mut result = 0u64;
    let mut shift = 0u32;
    while *pos < buf.len() {
        let byte = buf[*pos];
        *pos += 1;
        // Guard the 10th byte (shift == 63): only bit 0 is valid in u64 varints.
        if shift == 63 && (byte & 0xfe) != 0 {
            return Err(ToolError::InvalidInput(
                "Protobuf varint overflow (> 64 bits)".to_owned(),
            ));
        }
        result |= ((byte & 0x7f) as u64) << shift;
        if (byte & 0x80) == 0 {
            return Ok(result);
        }
        shift += 7;
        if shift >= 64 {
            return Err(ToolError::InvalidInput(
                "Protobuf varint overflow (>= 64 bits)".to_owned(),
            ));
        }
    }
    Err(ToolError::InvalidInput(
        "truncated Protobuf varint at end of buffer".to_owned(),
    ))
}

fn decode_protobuf_wire(
    buf: &[u8],
    depth: usize,
    cancel: &CancellationToken,
) -> ToolResult<Vec<Value>> {
    let mut pos = 0usize;
    let mut fields = Vec::new();

    while pos < buf.len() {
        if fields.len().is_multiple_of(256) {
            cancel.check()?;
        }
        let tag = read_varint(buf, &mut pos)?;
        let field_number = tag >> 3;
        let wire_type = (tag & 0x07) as u8;
        if field_number == 0 {
            return Err(ToolError::InvalidInput(
                "invalid Protobuf field_number 0".to_owned(),
            ));
        }

        let entry = match wire_type {
            0 => {
                let v = read_varint(buf, &mut pos)?;
                let zigzag = ((v >> 1) as i64) ^ (-((v & 1) as i64));
                json!({
                    "field": field_number,
                    "wire_type": "varint",
                    "uint64": v,
                    "int64": v as i64,
                    "sint64_zigzag": zigzag,
                })
            }
            1 => {
                let end = pos
                    .checked_add(8)
                    .filter(|&e| e <= buf.len())
                    .ok_or_else(|| {
                        ToolError::InvalidInput("truncated 64-bit Protobuf field".to_owned())
                    })?;
                let mut arr = [0u8; 8];
                arr.copy_from_slice(&buf[pos..end]);
                pos = end;
                json!({
                    "field": field_number,
                    "wire_type": "fixed64",
                    "uint64": u64::from_le_bytes(arr),
                    "float64": f64::from_le_bytes(arr),
                })
            }
            2 => {
                let raw_len = read_varint(buf, &mut pos)?;
                let len = usize::try_from(raw_len).map_err(|_| {
                    ToolError::InvalidInput(
                        "Protobuf length-delimited field exceeds addressable memory".to_owned(),
                    )
                })?;
                let end = pos
                    .checked_add(len)
                    .filter(|&e| e <= buf.len())
                    .ok_or_else(|| {
                        ToolError::InvalidInput(
                            "truncated length-delimited Protobuf field".to_owned(),
                        )
                    })?;
                let slice = &buf[pos..end];
                pos = end;

                decode_length_delimited_entry(field_number, slice, depth, cancel)
            }
            5 => {
                let end = pos
                    .checked_add(4)
                    .filter(|&e| e <= buf.len())
                    .ok_or_else(|| {
                        ToolError::InvalidInput("truncated 32-bit Protobuf field".to_owned())
                    })?;
                let mut arr = [0u8; 4];
                arr.copy_from_slice(&buf[pos..end]);
                pos = end;
                json!({
                    "field": field_number,
                    "wire_type": "fixed32",
                    "uint32": u32::from_le_bytes(arr),
                    "float32": f32::from_le_bytes(arr),
                })
            }
            other => {
                return Err(ToolError::InvalidInput(format!(
                    "unsupported Protobuf wire_type `{other}` at field {field_number}"
                )));
            }
        };
        fields.push(entry);
    }

    Ok(fields)
}

fn decode_length_delimited_entry(
    field_number: u64,
    slice: &[u8],
    depth: usize,
    cancel: &CancellationToken,
) -> Value {
    let len = slice.len();
    if let Ok(utf8) = std::str::from_utf8(slice) {
        if utf8
            .chars()
            .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        {
            return json!({
                "field": field_number,
                "wire_type": "length-delimited",
                "length": len,
                "utf8": utf8,
            });
        }
    }
    if depth < 4 && !slice.is_empty() {
        if let Ok(nested) = decode_protobuf_wire(slice, depth + 1, cancel) {
            if !nested.is_empty() {
                return json!({
                    "field": field_number,
                    "wire_type": "nested-message",
                    "length": len,
                    "fields": nested,
                });
            }
        }
    }
    json!({
        "field": field_number,
        "wire_type": "bytes",
        "length": len,
        "hex": hex_bytes(slice),
    })
}
