//! Streaming binary file comparison tool.

use crate::BinarySource;
use crate::{
    CancellationToken, OptionSpec, Tool, ToolCategory, ToolError, ToolInput, ToolOptions,
    ToolOutput, ToolResult, ToolSample,
};
use serde_json::json;
use std::fmt::Write;
use std::io::{Cursor, Read, Seek, SeekFrom};

/// Streams two binary inputs and locates contiguous differing byte ranges.
pub struct FileCompareTool;

impl Tool for FileCompareTool {
    fn id(&self) -> &'static str {
        "file-compare"
    }
    fn name(&self) -> &'static str {
        "Binary File Comparison"
    }
    fn summary(&self) -> &'static str {
        "Stream files and locate contiguous differences with hex context"
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }
    fn keywords(&self) -> &'static [&'static str] {
        &["binary", "hex", "compare", "diff", "bytes"]
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::int_opt(
                "offset",
                "Start Offset",
                "First byte to compare",
                0,
                Some(0),
                Some(9007199254740991),
            ),
            OptionSpec::int_opt(
                "length",
                "Length",
                "Bytes to compare, zero for all remaining bytes",
                0,
                Some(0),
                Some(9007199254740991),
            ),
            OptionSpec::int_opt(
                "max_ranges",
                "Maximum Ranges",
                "Maximum ranges to display, all differences are counted",
                100,
                Some(1),
                Some(10000),
            ),
            OptionSpec::int_opt(
                "context_bytes",
                "Context Bytes",
                "Bytes around each first differing byte",
                8,
                Some(0),
                Some(64),
            ),
            OptionSpec::select_opt(
                "output",
                "Output Format",
                "Hex comparison or JSON",
                vec!["report", "json"],
                "report",
            ),
        ]
    }
    fn is_two_pane(&self) -> bool {
        true
    }
    fn accepts_binary_pair(&self) -> bool {
        true
    }
    fn accepts_binary_input(&self) -> bool {
        true
    }
    fn supports_change_jump(&self) -> bool {
        true
    }
    fn two_pane_labels(&self) -> (&'static str, &'static str, &'static str) {
        ("Left file", "Right file", "Byte differences")
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::pair(
            "data:application/octet-stream;base64,AP8Q",
            "data:application/octet-stream;base64,AAAQIA==",
        ))
    }
    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let sources;
        let (a, b) = match input {
            ToolInput::BinaryPair { left, right } => (left, right),
            _ => {
                let (left, right) = crate::tools::util::extract_pair(input)?;
                sources = (
                    BinarySource::from_inline(&left)?,
                    BinarySource::from_inline(&right)?,
                );
                (&sources.0, &sources.1)
            }
        };
        let offset = options.get_i64("offset", 0).max(0) as u64;
        let length = options.get_i64("length", 0).max(0) as u64;
        let max = options.get_i64("max_ranges", 100).clamp(1, 10000) as usize;
        let context = options.get_i64("context_bytes", 8).clamp(0, 64) as usize;
        let (mut a, left_size) = open(a, offset)?;
        let (mut b, right_size) = open(b, offset)?;
        let available = left_size.max(right_size).saturating_sub(offset);
        let total = if length == 0 {
            available
        } else {
            length.min(available)
        };
        let mut ranges = Vec::new();
        let mut different = 0u64;
        let mut start = None;
        let mut truncated = false;
        let mut push = |begin: u64, end: u64| {
            if ranges.len() < max {
                ranges.push((begin, end));
            } else {
                truncated = true;
            }
        };
        let mut left = vec![0; 65536];
        let mut right = vec![0; 65536];
        let mut pos = offset;
        let finish = offset + total;
        while pos < finish {
            cancel.check()?;
            let n = (finish - pos).min(65536) as usize;
            let l = &mut left[..left_size.saturating_sub(pos).min(n as u64) as usize];
            let r = &mut right[..right_size.saturating_sub(pos).min(n as u64) as usize];
            a.read_exact(l).map_err(io_error)?;
            b.read_exact(r).map_err(io_error)?;
            if l == r {
                if let Some(begin) = start.take() {
                    push(begin, pos);
                }
            } else {
                for i in 0..n {
                    if l.get(i) != r.get(i) {
                        different += 1;
                        start.get_or_insert(pos + i as u64);
                    } else if let Some(begin) = start.take() {
                        push(begin, pos + i as u64);
                    }
                }
            }
            pos += n as u64;
        }
        if let Some(begin) = start {
            push(begin, pos);
        }
        let first = ranges.first().map(|r| r.0);
        let mut report = format!(
            "{different} / {total} different bytes   Left: {left_size}   Right: {right_size}\n"
        );
        let mut details = Vec::new();
        for (start, end) in ranges {
            cancel.check()?;
            let base = start.saturating_sub(context as u64);
            let len = (start - base) as usize + 1 + context;
            let left = preview(&mut *a, left_size, base, len)?;
            let right = preview(&mut *b, right_size, base, len)?;
            let _ = writeln!(
                report,
                "@{start:08X}..{end:08X}  [{base:08X}]  {left:<width$} | {right}",
                width = 3 * len - 1
            );
            details.push(
                json!({"start":start,"end":end,"context_start":base,"left":left,"right":right}),
            );
        }
        if truncated {
            report.push('…');
        }
        let data = json!({"equal":different==0,"first_diff":first,"different_bytes":different,"compared_bytes":total,"left_size":left_size,"right_size":right_size,"ratio":different as f64 / total.max(1) as f64,"truncated":truncated,"ranges":details});
        if options.get_str("output", "") == "json" {
            report = serde_json::to_string_pretty(&data)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
        }
        Ok(ToolOutput::with_structured(report, data))
    }
}

trait Reader: Read + Seek {}
impl<T: Read + Seek> Reader for T {}
fn io_error(e: impl std::fmt::Display) -> ToolError {
    ToolError::Execution(e.to_string())
}
fn open(source: &BinarySource, offset: u64) -> ToolResult<(Box<dyn Reader + '_>, u64)> {
    let mut reader: Box<dyn Reader> = match source {
        BinarySource::Bytes(bytes) => Box::new(Cursor::new(bytes)),
        BinarySource::File(path) => Box::new(
            std::fs::File::open(path)
                .map_err(|e| ToolError::InvalidInput(format!("{}: {e}", path.display())))?,
        ),
    };
    let size = reader.seek(SeekFrom::End(0)).map_err(io_error)?;
    reader
        .seek(SeekFrom::Start(offset.min(size)))
        .map_err(io_error)?;
    Ok((reader, size))
}
fn preview(reader: &mut dyn Reader, size: u64, start: u64, len: usize) -> ToolResult<String> {
    let mut bytes = vec![0; size.saturating_sub(start).min(len as u64) as usize];
    reader
        .seek(SeekFrom::Start(start.min(size)))
        .map_err(io_error)?;
    reader.read_exact(&mut bytes).map_err(io_error)?;
    Ok(bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" "))
}
