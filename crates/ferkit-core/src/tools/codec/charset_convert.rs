//! Character encoding detection, mojibake repair, and charset conversion tool.

use crate::tools::util::{decode_base64_auto, strip_data_uri};
use crate::{
    CancellationToken, OptionSpec, Tool, ToolCategory, ToolError, ToolInput, ToolOptions,
    ToolOutput, ToolResult, ToolSample,
};
use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{EncoderResult, Encoding, UTF_16BE, UTF_16LE, UTF_8};
use serde_json::json;

/// Tool for detecting character encodings, repairing mojibake, and converting byte charsets.
pub struct CharsetConvertTool;

impl Tool for CharsetConvertTool {
    fn id(&self) -> &'static str {
        "charset-convert"
    }
    fn name(&self) -> &'static str {
        "Character Encoding Converter"
    }
    fn summary(&self) -> &'static str {
        "Detect file encodings, repair misdecoded text and export encoded bytes"
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }
    fn accepts_binary_input(&self) -> bool {
        true
    }
    fn keywords(&self) -> &'static [&'static str] {
        &[
            "gbk",
            "gb18030",
            "big5",
            "utf-16",
            "shift_jis",
            "mojibake",
            "bom",
        ]
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Convert bytes or undo a previous incorrect decoding",
                vec!["convert", "repair"],
                "convert",
            ),
            OptionSpec::select_opt(
                "from",
                "Source Encoding",
                "Encoding of the original bytes",
                vec![
                    "auto",
                    "utf-8",
                    "utf-16le",
                    "utf-16be",
                    "gbk",
                    "gb18030",
                    "big5",
                    "shift_jis",
                    "windows-1252",
                ],
                "auto",
            ),
            OptionSpec::select_opt(
                "to",
                "Target Encoding",
                "File or attachment encoding",
                vec![
                    "utf-8",
                    "utf-16le",
                    "utf-16be",
                    "gbk",
                    "gb18030",
                    "big5",
                    "shift_jis",
                    "windows-1252",
                ],
                "utf-8",
            ),
            OptionSpec::select_opt(
                "misread_as",
                "Misread As",
                "Encoding incorrectly used to display the text",
                vec![
                    "utf-8",
                    "utf-16le",
                    "utf-16be",
                    "gbk",
                    "gb18030",
                    "big5",
                    "shift_jis",
                    "windows-1252",
                ],
                "windows-1252",
            ),
            OptionSpec::select_opt(
                "errors",
                "Invalid Characters",
                "Replace malformed input or unrepresentable characters",
                vec!["strict", "replace"],
                "strict",
            ),
            OptionSpec::select_opt(
                "bom",
                "Byte Order Mark",
                "Add, remove, or preserve an existing Unicode BOM",
                vec!["remove", "add", "preserve"],
                "remove",
            ),
            OptionSpec::select_opt(
                "input_encoding",
                "Input Source",
                "Read original bytes, a Base64 data URI or the previous attachment",
                vec!["text", "data-uri", "previous-binary"],
                "text",
            ),
        ]
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("中文 · café"))
    }
    fn output_extension(&self, _: &ToolOptions) -> &'static str {
        "txt"
    }
    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let strict = options.get_str("errors", "strict") == "strict";
        let mut raw = match options.get_str("input_encoding", "text") {
            "data-uri" => {
                let text = input.try_borrow_text()?;
                let (_, payload) = strip_data_uri(text.trim())
                    .ok_or_else(|| ToolError::InvalidInput("Expected a base64 data URI".into()))?;
                decode_base64_auto(payload).map_err(|e| ToolError::InvalidInput(e.to_string()))?
            }
            "previous-binary" if !matches!(input, ToolInput::Bytes(_)) => {
                return Err(ToolError::InvalidInput(
                    "Expected previous binary attachment".into(),
                ))
            }
            _ => {
                let mut raw = Vec::new();
                input.for_each_chunk(|chunk| {
                    cancel.check()?;
                    raw.extend_from_slice(chunk);
                    Ok(())
                })?;
                raw
            }
        };
        let mut lossy = false;
        if options.get_str("mode", "") == "repair" {
            let text =
                std::str::from_utf8(&raw).map_err(|e| ToolError::InvalidInput(e.to_string()))?;
            raw = encode(
                text,
                encoding(options.get_str("misread_as", "windows-1252"))?,
                strict,
                &mut lossy,
                cancel,
            )?;
        }
        let bom = Encoding::for_bom(&raw);
        let from = match options.get_str("from", "auto") {
            "auto" => {
                if let Some((enc, _)) = bom {
                    enc
                } else if std::str::from_utf8(&raw).is_ok() {
                    UTF_8
                } else {
                    let mut detector = EncodingDetector::new(Iso2022JpDetection::Deny);
                    for part in raw.chunks(65536) {
                        cancel.check()?;
                        detector.feed(part, false);
                    }
                    detector.feed(&[], true);
                    detector.guess(None, Utf8Detection::Deny)
                }
            }
            name => encoding(name)?,
        };
        let skip = bom.filter(|(enc, _)| *enc == from).map_or(0, |(_, n)| n);
        let (text, malformed) = from.decode_without_bom_handling(&raw[skip..]);
        if malformed && strict {
            return Err(ToolError::InvalidInput(format!(
                "Invalid {} byte sequence",
                from.name()
            )));
        }
        lossy |= malformed;
        let to = encoding(options.get_str("to", "utf-8"))?;
        let add = match options.get_str("bom", "remove") {
            "add" => true,
            "preserve" => skip != 0,
            _ => false,
        };
        let mut bytes = encode(&text, to, strict, &mut lossy, cancel)?;
        if add {
            let marker = &match to.name() {
                "UTF-8" => &[0xef, 0xbb, 0xbf][..],
                "UTF-16LE" => &[0xff, 0xfe][..],
                "UTF-16BE" => &[0xfe, 0xff][..],
                _ => return Err(ToolError::InvalidInput(format!("{} has no BOM", to.name()))),
            };
            bytes.splice(..0, marker.iter().copied());
        }
        let preview = if lossy {
            to.decode_without_bom_handling(
                &bytes[if add {
                    Encoding::for_bom(&bytes).map_or(0, |(_, n)| n)
                } else {
                    0
                }..],
            )
            .0
            .into_owned()
        } else {
            text.into_owned()
        };
        Ok(ToolOutput::with_structured(preview,json!({"from":from.name(),"to":to.name(),"lossy":lossy,"bom":add,"byte_length":bytes.len()})).with_binary(bytes,format!("text/plain; charset={}",to.name())))
    }
}

fn encoding(name: &str) -> ToolResult<&'static Encoding> {
    Encoding::for_label(name.as_bytes())
        .ok_or_else(|| ToolError::InvalidInput(format!("Unknown charset: {name}")))
}

fn encode(
    text: &str,
    enc: &'static Encoding,
    strict: bool,
    lossy: &mut bool,
    cancel: &CancellationToken,
) -> ToolResult<Vec<u8>> {
    if enc == UTF_8 {
        return Ok(text.as_bytes().to_vec());
    }
    let mut bytes = Vec::with_capacity(text.len());
    if enc == UTF_16LE || enc == UTF_16BE {
        for (i, u) in text.encode_utf16().enumerate() {
            if i.is_multiple_of(32768) {
                cancel.check()?;
            }
            let pair = if enc == UTF_16LE {
                u.to_le_bytes()
            } else {
                u.to_be_bytes()
            };
            bytes.extend_from_slice(&pair);
        }
        return Ok(bytes);
    }
    let mut encoder = enc.new_encoder();
    let mut pos = 0;
    let mut buf = [0; 16384];
    loop {
        cancel.check()?;
        let (result, read, written) =
            encoder.encode_from_utf8_without_replacement(&text[pos..], &mut buf, true);
        bytes.extend_from_slice(&buf[..written]);
        pos += read;
        match result {
            EncoderResult::InputEmpty => break,
            EncoderResult::OutputFull => continue,
            EncoderResult::Unmappable(c) => {
                if strict {
                    return Err(ToolError::InvalidInput(format!(
                        "U+{:04X} at UTF-8 byte {} cannot be encoded as {}",
                        c as u32,
                        pos.saturating_sub(c.len_utf8()),
                        enc.name()
                    )));
                }
                *lossy = true;
                bytes.push(b'?');
            }
        }
    }
    Ok(bytes)
}
