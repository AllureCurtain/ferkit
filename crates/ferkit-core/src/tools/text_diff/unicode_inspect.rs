//! Unicode scalar, grapheme, control-character inspection, and normalization tool.

use crate::{
    CancellationToken, OptionSpec, Tool, ToolCategory, ToolError, ToolInput, ToolOptions,
    ToolOutput, ToolResult, ToolSample,
};
use serde_json::json;
use std::fmt::Write;
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

/// Inspects Unicode scalars, graphemes, hidden controls, and normalization forms.
pub struct UnicodeInspectTool;

impl Tool for UnicodeInspectTool {
    fn id(&self) -> &'static str {
        "unicode-inspect"
    }
    fn name(&self) -> &'static str {
        "Unicode Inspector"
    }
    fn summary(&self) -> &'static str {
        "Inspect code points, graphemes and hidden controls or normalize Unicode"
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }
    fn supports_range_highlights(&self) -> bool {
        true
    }
    fn keywords(&self) -> &'static [&'static str] {
        &[
            "unicode",
            "utf8",
            "utf16",
            "grapheme",
            "nfc",
            "nfkc",
            "bidi",
            "zero-width",
        ]
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "unit",
                "Unit",
                "Group by scalar value or extended grapheme cluster",
                vec!["scalar", "grapheme"],
                "scalar",
            ),
            OptionSpec::select_opt(
                "normalization",
                "Normalization",
                "Normalize after inspecting the original text",
                vec!["none", "nfc", "nfd", "nfkc", "nfkd"],
                "none",
            ),
            OptionSpec::select_opt(
                "output",
                "Output Format",
                "Report, full normalized text or JSON",
                vec!["report", "normalized", "json"],
                "report",
            ),
            OptionSpec::int_opt(
                "limit",
                "Row Limit",
                "Maximum detail rows, totals cover the full input",
                1000,
                Some(1),
                Some(10000),
            ),
        ]
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("e\u{0301}👩‍💻"))
    }
    fn syntax_languages(&self, o: &ToolOptions) -> (Option<&'static str>, Option<&'static str>) {
        (None, (o.get_str("output", "") == "json").then_some("json"))
    }
    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let text = input.try_borrow_text()?;
        let unit = options.get_str("unit", "scalar");
        let form = options.get_str("normalization", "none");
        let output = options.get_str("output", "report");
        let limit = options.get_i64("limit", 1000).clamp(1, 10000) as usize;
        let mut scalars = 0usize;
        let mut utf16 = 0usize;
        let mut graphemes = 0usize;
        let mut controls = 0usize;
        let mut matches = Vec::new();
        let mut rows = Vec::new();
        let mut report = String::new();
        let mut add = |start: usize, s: &str| {
            if rows.len() >= limit {
                return;
            }
            let points = s
                .chars()
                .map(|c| format!("U+{:04X}", c as u32))
                .collect::<Vec<_>>();
            let bytes = hex::encode_upper(s);
            let units = s
                .encode_utf16()
                .map(|u| format!("{u:04X}"))
                .collect::<Vec<_>>();
            let flags = s.chars().filter_map(control).collect::<Vec<_>>();
            if output == "report" {
                let _ = writeln!(
                    report,
                    "@{start}  {s:?}  {}  UTF-8 {bytes}  UTF-16 {}  {}",
                    points.join(" "),
                    units.join(" "),
                    flags.join(", ")
                );
            }
            rows.push(json!({"start":start,"end":start+s.len(),"text":s,"code_points":points,"utf8":bytes,"utf16":units,"flags":flags}));
        };
        for (start, g) in text.grapheme_indices(true) {
            if graphemes.is_multiple_of(1024) {
                cancel.check()?;
            }
            graphemes += 1;
            if unit == "grapheme" {
                add(start, g);
            }
            for (i, c) in g.char_indices() {
                scalars += 1;
                utf16 += c.len_utf16();
                if unit == "scalar" {
                    add(start + i, &g[i..i + c.len_utf8()]);
                }
                if let Some(flag) = control(c) {
                    controls += 1;
                    if matches.len() < limit {
                        matches
                            .push(json!({"start":start+i,"end":start+i+c.len_utf8(),"kind":flag}));
                    }
                }
            }
        }
        let normalized: String = match form {
            "nfc" => text.nfc().collect(),
            "nfd" => text.nfd().collect(),
            "nfkc" => text.nfkc().collect(),
            "nfkd" => text.nfkd().collect(),
            "none" => text.to_string(),
            _ => return Err(ToolError::InvalidInput("Unknown normalization form".into())),
        };
        cancel.check()?;
        let truncated = if unit == "scalar" { scalars } else { graphemes } > limit;
        let mut data = json!({"utf8_bytes":text.len(),"utf16_units":utf16,"scalars":scalars,"graphemes":graphemes,"controls":controls,"matches":matches,"unit":unit,"normalization":form,"changed":normalized!=*text,"truncated":truncated});
        data["units"] = serde_json::Value::Array(rows);
        if normalized.len() <= 65536 {
            data["normalized"] = json!(normalized);
        } else {
            data["normalized_omitted"] = json!(true);
        }
        let result = match output {
            "normalized" => normalized,
            "json" => serde_json::to_string_pretty(&data)
                .map_err(|e| ToolError::Execution(e.to_string()))?,
            _ => {
                let mut header=format!("UTF-8: {} bytes   UTF-16: {utf16} units   Scalars: {scalars}   Graphemes: {graphemes}   Controls: {controls}\n",text.len());
                if form != "none" {
                    let _ = writeln!(
                        header,
                        "Original: {:?}\n{form}: {:?}",
                        text.chars().take(256).collect::<String>(),
                        normalized.chars().take(256).collect::<String>()
                    );
                }
                header.push_str(&report);
                if truncated {
                    header.push('…');
                }
                header
            }
        };
        Ok(ToolOutput::with_structured(result, data))
    }
}

fn control(c: char) -> Option<&'static str> {
    match c {
        '\u{061c}'
        | '\u{200e}'
        | '\u{200f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2066}'..='\u{2069}' => Some("bidi"),
        '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}' => Some("zero-width"),
        _ => None,
    }
}
