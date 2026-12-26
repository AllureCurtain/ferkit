//! Streaming converter between NDJSON / JSON Lines and JSON arrays.

use crate::{
    CancellationToken, OptionSpec, Tool, ToolCategory, ToolError, ToolInput, ToolOptions,
    ToolOutput, ToolResult, ToolSample,
};
use crate::{Confidence, OptionValue};
use serde::de::{Deserializer, SeqAccess, Visitor};
use serde_json::json;
use serde_json::value::RawValue;

/// Tool for converting between NDJSON/JSONL streams and JSON arrays with per-line diagnostics.
pub struct JsonlConvertTool;

impl Tool for JsonlConvertTool {
    fn id(&self) -> &'static str {
        "jsonl-convert"
    }
    fn name(&self) -> &'static str {
        "JSON Lines Converter"
    }
    fn summary(&self) -> &'static str {
        "Convert NDJSON and JSON arrays with per-line diagnostics"
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }
    fn supports_streaming_stdin(&self) -> bool {
        true
    }
    fn keywords(&self) -> &'static [&'static str] {
        &["ndjson", "jsonlines", "json", "array", "records"]
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "direction",
                "Direction",
                "Read one value per line or split a JSON array",
                vec!["jsonl-to-array", "array-to-jsonl"],
                "jsonl-to-array",
            ),
            OptionSpec::select_opt(
                "blank_lines",
                "Blank Lines",
                "Skip blank lines or treat them as invalid records",
                vec!["skip", "error"],
                "skip",
            ),
            OptionSpec::select_opt(
                "on_error",
                "Invalid Records",
                "Stop at the first invalid line or skip it and report up to 100 errors",
                vec!["stop", "skip"],
                "stop",
            ),
        ]
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["ndjson", "jsonl"]
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("{\"id\":1}\n{\"id\":2}"))
    }
    fn syntax_languages(&self, _: &ToolOptions) -> (Option<&'static str>, Option<&'static str>) {
        (Some("json"), Some("json"))
    }
    fn output_extension(&self, o: &ToolOptions) -> &'static str {
        if o.get_str("direction", "") == "array-to-jsonl" {
            "jsonl"
        } else {
            "json"
        }
    }
    fn invert_options(&self, o: &mut ToolOptions) -> bool {
        let next = if o.get_str("direction", "") == "array-to-jsonl" {
            "jsonl-to-array"
        } else {
            "array-to-jsonl"
        };
        o.insert("direction", OptionValue::Text(next.to_owned()));
        true
    }
    fn detect(&self, sample: &str) -> Confidence {
        let mut lines = sample.lines().filter(|s| !s.trim().is_empty());
        if (0..2).all(|_| {
            lines.next().is_some_and(|l| {
                l.trim_start().starts_with('{') && serde_json::from_str::<&RawValue>(l).is_ok()
            })
        }) {
            Confidence::new(0.93)
        } else {
            Confidence::NONE
        }
    }
    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let direction = options.get_str("direction", "jsonl-to-array");
        let mut records = 0usize;
        let mut skipped_blank = 0usize;
        let mut invalid_count = 0usize;
        let mut errors = Vec::new();
        let mut out = String::new();
        if direction == "array-to-jsonl" {
            let text = input.try_borrow_text()?;
            let mut de = serde_json::Deserializer::from_str(text.trim_start_matches('\u{feff}'));
            let result = (&mut de)
                .deserialize_seq(ArrayLines {
                    out: &mut out,
                    cancel,
                })
                .and_then(|n| de.end().map(|_| n));
            cancel.check()?;
            records = result.map_err(|e| ToolError::InvalidInput(e.to_string()))?;
        } else {
            out.push('[');
            let mut line = 0usize;
            let mut consume = |bytes: &[u8]| -> ToolResult<()> {
                cancel.check()?;
                line += 1;
                let bytes = if line == 1 {
                    bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)
                } else {
                    bytes
                };
                if bytes.iter().all(u8::is_ascii_whitespace)
                    && options.get_str("blank_lines", "skip") == "skip"
                {
                    skipped_blank += 1;
                    return Ok(());
                }
                match serde_json::from_slice::<&RawValue>(bytes) {
                    Ok(value) => {
                        if records > 0 {
                            out.push(',');
                        }
                        out.push_str(value.get());
                        records += 1;
                    }
                    Err(e) => {
                        let column = e.column().max(1);
                        let message = e.to_string();
                        let reason = message.split(" at line ").next().unwrap_or(&message);
                        if options.get_str("on_error", "stop") == "stop" {
                            return Err(ToolError::InvalidInput(format!(
                                "line {line}, column {column}: {reason}"
                            )));
                        }
                        invalid_count += 1;
                        if errors.len() < 100 {
                            errors.push(json!({"line":line,"column":column,"message":reason}));
                        }
                    }
                }
                Ok(())
            };
            // Split on bytes so that UTF-8 and CRLF may span arbitrary file or rope chunks.
            let mut pending = Vec::new();
            input.for_each_chunk(|chunk| {
                cancel.check()?;
                for piece in chunk.split_inclusive(|b| *b == b'\n') {
                    if let Some(end) = piece.strip_suffix(b"\n") {
                        if pending.is_empty() {
                            consume(end)?;
                        } else {
                            pending.extend_from_slice(end);
                            consume(&pending)?;
                            pending.clear();
                        }
                    } else {
                        pending.extend_from_slice(piece);
                    }
                }
                Ok(())
            })?;
            if !pending.is_empty() {
                consume(&pending)?;
            }
            out.push(']');
        }
        Ok(ToolOutput::with_structured(
            out,
            json!({"direction":direction,"records":records,"skipped_blank":skipped_blank,"invalid_count":invalid_count,"truncated":invalid_count>errors.len(),"errors":errors}),
        ))
    }
}

// Borrow each validated JSON value independently to preserve large numbers and duplicate keys.
struct ArrayLines<'a> {
    out: &'a mut String,
    cancel: &'a CancellationToken,
}
impl<'de> Visitor<'de> for ArrayLines<'_> {
    type Value = usize;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a JSON array")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<usize, A::Error> {
        let mut count = 0;
        while let Some(value) = seq.next_element::<&RawValue>()? {
            self.cancel.check().map_err(serde::de::Error::custom)?;
            if count > 0 {
                self.out.push('\n');
            }
            // Literal line breaks cannot occur inside validated JSON strings.
            for part in value.get().split(['\r', '\n']) {
                self.out.push_str(part);
            }
            count += 1;
        }
        Ok(count)
    }
}
