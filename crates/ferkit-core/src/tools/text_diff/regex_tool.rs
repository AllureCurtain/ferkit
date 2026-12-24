//! Linear-time ReDoS-immune Regular Expression tester & replacer backed by `regex`.

use regex::RegexBuilder;
use serde_json::{json, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Evaluates regular expressions with capture groups and optional replacement preview.
pub struct RegexTestTool;

impl Tool for RegexTestTool {
    fn id(&self) -> &'static str {
        "regex-test"
    }

    fn name(&self) -> &'static str {
        "Regex Tester & Replacer"
    }

    fn summary(&self) -> &'static str {
        "Match regular expressions in linear time with capture groups and replacement preview"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }

    fn supports_range_highlights(&self) -> bool {
        true
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["regex", "rgx"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["regex", "regexp", "pattern", "match", "capture", "replace"]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::text_opt(
                "pattern",
                "Regex Pattern",
                "Rust regular expression syntax (guaranteed linear-time DFA execution)",
                r"([a-z][a-z0-9-]*)-(\d+\.\d+\.\d+)",
            )
            .as_wide(),
            OptionSpec::bool_opt(
                "case_insensitive",
                "Case Insensitive (`i`)",
                "Match letters regardless of ASCII/Unicode case",
                false,
            ),
            OptionSpec::bool_opt(
                "multi_line",
                "Multi-Line (`m`)",
                "Make `^` and `$` match start/end of lines",
                true,
            ),
            OptionSpec::bool_opt(
                "replace_mode",
                "Replace Mode",
                "Emit replaced text (enables replacing matches with an empty string to delete matches)",
                false,
            ),
            OptionSpec::text_opt(
                "replace_with",
                "Replace With (Optional)",
                "Replacement template (`$1`, `$name`); setting a non-empty value also enables replacement output",
                "",
            ),
            OptionSpec::select_opt("output","Output","Export captured matches as a table or JSON lines",vec!["json","csv","jsonl"],"json"),
            OptionSpec::int_opt(
                "max_matches",
                "Max Matches",
                "Cap captured match records for huge log files",
                1000,
                Some(1),
                Some(100_000),
            ),
        ]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn output_extension(&self, o: &ToolOptions) -> &'static str {
        if o.get_bool("replace_mode", false) || !o.get_str("replace_with", "").is_empty() {
            return "txt";
        }
        match o.get_str("output", "json") {
            "csv" => "csv",
            "jsonl" => "jsonl",
            _ => "json",
        }
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            "ferkit-0.1.0\nferkit-cli-0.1.0\ngpui-kit-1.0.0\n",
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let pattern = options.get_str("pattern", "");
        if pattern.is_empty() {
            return Err(ToolError::InvalidOption {
                key: "pattern".to_owned(),
                reason: "regex `pattern` option must not be empty".to_owned(),
            });
        }

        let re = RegexBuilder::new(pattern)
            .case_insensitive(options.get_bool("case_insensitive", false))
            .multi_line(options.get_bool("multi_line", true))
            .build()
            .map_err(|e| ToolError::InvalidOption {
                key: "pattern".to_owned(),
                reason: format!("regex compile error: {e}"),
            })?;

        let haystack = input.try_borrow_text()?;
        let max_matches = options.get_i64("max_matches", 1000).max(1) as usize;
        let group_names: Vec<Option<&str>> = re.capture_names().collect();

        let mut matches_json: Vec<Value> = Vec::new();
        let mut truncated = false;
        for (idx, caps) in re.captures_iter(&haystack).enumerate() {
            if idx.is_multiple_of(256) {
                cancel.check()?;
            }
            if idx >= max_matches {
                truncated = true;
                break;
            }
            let Some(full) = caps.get(0) else { continue };
            let mut groups = Vec::new();
            for g_idx in 1..caps.len() {
                if let Some(m) = caps.get(g_idx) {
                    groups.push(json!({
                        "index": g_idx,
                        "name": group_names.get(g_idx).copied().flatten(),
                        "text": m.as_str(),
                        "start": m.start(),
                        "end": m.end(),
                    }));
                }
            }
            matches_json.push(json!({
                "match": full.as_str(),
                "start": full.start(),
                "end": full.end(),
                "groups": groups,
            }));
        }

        let replace_mode = options.get_bool("replace_mode", false);
        let replace_with = options.get_str("replace_with", "");
        let replaced = (replace_mode || !replace_with.is_empty())
            .then(|| re.replace_all(&haystack, replace_with).into_owned());

        let count = matches_json.len();
        let mut structured = json!({
            "pattern": pattern,
            "match_count": count,
            "truncated": truncated,
            "matches": matches_json,
            "replaced": replaced,
        });

        let text = match (&replaced, options.get_str("output", "json")) {
            (Some(rep), _) => rep.clone(),
            (None, "jsonl") => matches_json
                .iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
            (None, "csv") => {
                structured["format"] = json!("csv");
                let mut writer = csv::Writer::from_writer(Vec::new());
                let mut headers = vec!["start".to_owned(), "end".into(), "match".into()];
                for (i, name) in group_names.iter().enumerate().skip(1) {
                    headers.push(name.map_or_else(|| format!("group_{i}"), str::to_owned));
                }
                let err = |e: csv::Error| ToolError::Execution(e.to_string());
                writer.write_record(headers).map_err(err)?;
                for m in &matches_json {
                    cancel.check()?;
                    let mut record = vec![
                        m["start"].to_string(),
                        m["end"].to_string(),
                        m["match"].as_str().unwrap_or_default().to_owned(),
                    ];
                    record.resize(2 + group_names.len(), String::new());
                    for group in m["groups"].as_array().into_iter().flatten() {
                        if let (Some(index), Some(text)) =
                            (group["index"].as_u64(), group["text"].as_str())
                        {
                            record[2 + index as usize] = text.to_owned();
                        }
                    }
                    writer.write_record(record).map_err(err)?;
                }
                String::from_utf8(
                    writer
                        .into_inner()
                        .map_err(|e| ToolError::Execution(e.to_string()))?,
                )
                .map_err(|e| ToolError::Execution(e.to_string()))?
            }
            _ => serde_json::to_string_pretty(&structured)
                .map_err(|e| ToolError::Execution(e.to_string()))?,
        };

        Ok(ToolOutput::with_structured(text, structured))
    }
}
