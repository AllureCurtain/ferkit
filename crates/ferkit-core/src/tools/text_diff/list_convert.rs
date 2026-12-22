//! List Converter & SQL IN / Code Array Formatter (`list-convert`).

use std::collections::BTreeSet;

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Transforms newline/comma/tab-separated items into SQL `IN (...)`, JSON arrays, CSV, YAML,
/// Rust/Python/Go arrays, or custom-delimited wrapped lists.
pub struct ListConvertTool;

impl Tool for ListConvertTool {
    fn id(&self) -> &'static str {
        "list-convert"
    }

    fn name(&self) -> &'static str {
        "List Converter (SQL IN / JSON / Code)"
    }

    fn summary(&self) -> &'static str {
        "Convert a list into SQL IN (...), JSON array, CSV, YAML, Rust/Python/Go array, or custom quoted list"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["sql-in", "join-lines", "list-format"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "list", "sql", "in", "array", "csv", "json", "quote", "join", "dedup",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "preset",
                "Output Preset",
                "Target list formatting preset",
                vec![
                    "sql-in",
                    "sql-in-numeric",
                    "json-array",
                    "csv",
                    "yaml-list",
                    "rust-vec",
                    "python-list",
                    "go-slice",
                    "custom",
                ],
                "sql-in",
            ),
            OptionSpec::select_opt(
                "input_split",
                "Input Split",
                "How to split input items",
                vec!["lines", "comma", "whitespace", "auto"],
                "lines",
            ),
            OptionSpec::bool_opt(
                "trim",
                "Trim Items",
                "Trim whitespace around each item",
                true,
            ),
            OptionSpec::bool_opt("dedupe", "Deduplicate", "Remove duplicate items", false),
            OptionSpec::bool_opt("sort", "Sort", "Sort items alphabetically", false),
            OptionSpec::text_opt(
                "separator",
                "Custom Separator",
                "Delimiter for `custom` preset",
                ", ",
            )
            .as_compact(),
            OptionSpec::text_opt(
                "quote",
                "Custom Quote",
                "Wrap each item in `custom` preset",
                "'",
            )
            .as_compact(),
            OptionSpec::text_opt(
                "prefix",
                "Custom Prefix",
                "Leading wrapper for `custom` preset",
                "(",
            )
            .as_compact(),
            OptionSpec::text_opt(
                "suffix",
                "Custom Suffix",
                "Trailing wrapper for `custom` preset",
                ")",
            )
            .as_compact(),
        ]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        let out_lang = match options.get_str("preset", "sql-in") {
            "sql-in" | "sql-in-numeric" => Some("sql"),
            "json-array" => Some("json"),
            "yaml-list" => Some("yaml"),
            "rust-vec" => Some("rust"),
            "python-list" => Some("python"),
            "go-slice" => Some("go"),
            _ => None,
        };
        (None, out_lang)
    }

    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match options.get_str("preset", "sql-in") {
            "sql-in" | "sql-in-numeric" => "sql",
            "json-array" => "json",
            "csv" => "csv",
            "yaml-list" => "yaml",
            "rust-vec" => "rs",
            "python-list" => "py",
            "go-slice" => "go",
            _ => "txt",
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            "ord_1001\nord_1002\nord_1003\nord_1004\n",
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_to_text()?;
        let preset = options.get_str("preset", "sql-in");
        let split_mode = options.get_str("input_split", "lines");
        let trim = options.get_bool("trim", true);
        let dedupe = options.get_bool("dedupe", false);
        let sort = options.get_bool("sort", false);

        let mut items = split_items(&raw, split_mode, trim)?;
        if dedupe {
            let mut seen = BTreeSet::new();
            items.retain(|it| seen.insert(it.clone()));
        }
        if sort {
            items.sort();
        }

        let rendered = match preset {
            "sql-in" => {
                let inner: Vec<String> = items
                    .iter()
                    .map(|s| format!("'{}'", s.replace('\'', "''")))
                    .collect();
                format!("IN ({})", inner.join(", "))
            }
            "sql-in-numeric" => format!("IN ({})", items.join(", ")),
            "json-array" => serde_json::to_string_pretty(&items)
                .map_err(|e| ToolError::Execution(e.to_string()))?,
            "csv" => items
                .iter()
                .map(|s| {
                    if s.contains(',') || s.contains('"') || s.contains('\n') {
                        format!("\"{}\"", s.replace('"', "\"\""))
                    } else {
                        s.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(", "),
            "yaml-list" => items
                .iter()
                .map(|s| {
                    format!(
                        "- {}",
                        serde_json::to_string(s).unwrap_or_else(|_| s.clone())
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
            "rust-vec" => {
                let inner: Vec<String> = items
                    .iter()
                    .map(|s| serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\"")))
                    .collect();
                format!("vec![{}]", inner.join(", "))
            }
            "python-list" => {
                let inner: Vec<String> = items
                    .iter()
                    .map(|s| serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\"")))
                    .collect();
                format!("[{}]", inner.join(", "))
            }
            "go-slice" => {
                let inner: Vec<String> = items
                    .iter()
                    .map(|s| serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\"")))
                    .collect();
                format!("[]string{{{}}}", inner.join(", "))
            }
            "custom" => {
                let sep = options.get_str("separator", ", ");
                let quote = options.get_str("quote", "'");
                let prefix = options.get_str("prefix", "(");
                let suffix = options.get_str("suffix", ")");
                let inner: Vec<String> =
                    items.iter().map(|s| format!("{quote}{s}{quote}")).collect();
                format!("{prefix}{}{suffix}", inner.join(sep))
            }
            other => {
                return Err(ToolError::InvalidOption {
                    key: "preset".to_owned(),
                    reason: format!("unsupported preset `{other}`"),
                });
            }
        };

        Ok(ToolOutput::with_structured(
            rendered,
            json!({
                "preset": preset,
                "count": items.len(),
                "items": items,
            }),
        ))
    }
}

fn split_items(raw: &str, mode: &str, trim: bool) -> ToolResult<Vec<String>> {
    let actual_mode = if mode == "auto" {
        if raw.contains('\n') {
            "lines"
        } else if raw.contains(',') {
            "comma"
        } else {
            "whitespace"
        }
    } else {
        mode
    };

    let parts: Vec<&str> = match actual_mode {
        "lines" => raw.lines().collect(),
        "comma" => raw.split(',').collect(),
        "whitespace" => raw.split_whitespace().collect(),
        other => {
            return Err(ToolError::InvalidOption {
                key: "input_split".to_owned(),
                reason: format!("unsupported split mode `{other}`"),
            });
        }
    };

    Ok(parts
        .into_iter()
        .filter_map(|p| {
            let s = if trim { p.trim() } else { p };
            if s.is_empty() {
                None
            } else {
                Some(s.to_owned())
            }
        })
        .collect())
}
