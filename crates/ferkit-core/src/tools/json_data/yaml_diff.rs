//! Semantic YAML comparison tool.

use crate::{
    CancellationToken, OptionSpec, Tool, ToolCategory, ToolError, ToolInput, ToolOptions,
    ToolOutput, ToolResult, ToolSample,
};
use serde::Deserialize;
use serde_json::Value;

/// Compares two YAML documents semantically, resolving anchors and merge keys.
pub struct YamlDiffTool;

impl Tool for YamlDiffTool {
    fn id(&self) -> &'static str {
        "yaml-diff"
    }
    fn name(&self) -> &'static str {
        "Semantic YAML Diff"
    }
    fn summary(&self) -> &'static str {
        "Compare YAML documents by value, including anchors and type changes"
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }
    fn keywords(&self) -> &'static [&'static str] {
        &["yaml", "yml", "semantic", "compare", "patch"]
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::bool_opt(
                "ignore_array_order",
                "Ignore Array Order",
                "Treat nested arrays as multisets",
                false,
            ),
            OptionSpec::select_opt(
                "format",
                "Output Format",
                "Report, JSON or JSON Patch",
                vec!["report", "json", "json-patch"],
                "report",
            ),
        ]
    }
    fn is_two_pane(&self) -> bool {
        true
    }
    fn supports_change_jump(&self) -> bool {
        true
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::pair("a: 1", "a: '1'"))
    }
    fn syntax_languages(&self, o: &ToolOptions) -> (Option<&'static str>, Option<&'static str>) {
        (
            Some("yaml"),
            (o.get_str("format", "report") != "report").then_some("json"),
        )
    }
    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let (left, right) = match input {
            ToolInput::Pair { .. } | ToolInput::RopePair { .. } => {
                crate::tools::util::extract_pair(input)?
            }
            _ => {
                let text = input.try_borrow_text()?;
                let text = text.replace("\r\n", "\n");
                let (a, b) = text
                    .split_once("\n---FERKIT_SPLIT---\n")
                    .or_else(|| text.split_once("\n===\n"))
                    .ok_or_else(|| {
                        ToolError::InvalidInput(
                            "Use left/right inputs or a line containing === between YAML streams"
                                .into(),
                        )
                    })?;
                (a.to_owned(), b.to_owned())
            }
        };
        let parse = |text: &str| -> ToolResult<Vec<Value>> {
            serde_yaml_ng::Deserializer::from_str(text)
                .map(|doc| {
                    cancel.check()?;
                    let mut value = serde_yaml_ng::Value::deserialize(doc).map_err(invalid)?;
                    value.apply_merge().map_err(invalid)?;
                    serde_json::to_value(value).map_err(invalid)
                })
                .collect()
        };
        let mut a = parse(&left)?;
        let mut b = parse(&right)?;
        let (a, b) = if a.len() == 1 && b.len() == 1 {
            (a.remove(0), b.remove(0))
        } else {
            (Value::Array(a), Value::Array(b))
        };
        let mut result = super::json_diff::compare(&a, b, options, cancel)?;
        if options.get_str("format", "report") == "report" {
            result.text = result
                .text
                .replacen("JSON", "YAML", 1)
                .lines()
                .map(|line| {
                    if line.starts_with(['+', '-', '~']) {
                        format!("@{line}")
                    } else {
                        line.to_owned()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            if let Some(paths) = result
                .structured
                .as_ref()
                .and_then(|s| s["type_changes"].as_array())
                .filter(|p| !p.is_empty())
            {
                result
                    .text
                    .push_str(&format!("\nType changes: {}", Value::Array(paths.clone())));
            }
        }
        Ok(result)
    }
}

fn invalid(e: impl std::fmt::Display) -> ToolError {
    ToolError::InvalidInput(e.to_string())
}
