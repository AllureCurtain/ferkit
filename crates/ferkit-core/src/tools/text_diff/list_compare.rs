//! Two-pane List Set Operations (`list-compare`):
//! Intersection, union, left-only, right-only, and symmetric difference.

use std::collections::BTreeMap;

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};
use crate::tools::util::extract_pair;

/// Computes set operations between two line-delimited lists (intersection, union, differences).
pub struct ListCompareTool;

impl Tool for ListCompareTool {
    fn id(&self) -> &'static str {
        "list-compare"
    }

    fn name(&self) -> &'static str {
        "List Set Compare"
    }

    fn summary(&self) -> &'static str {
        "Compare two lists to find intersection, union, left-only, right-only, or symmetric difference"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["set-diff", "list-diff", "venn", "intersect"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "list",
            "compare",
            "set",
            "intersection",
            "union",
            "difference",
            "symmetric",
        ]
    }

    fn is_two_pane(&self) -> bool {
        true
    }

    fn two_pane_labels(&self) -> (&'static str, &'static str, &'static str) {
        ("List A (Left)", "List B (Right)", "Set Comparison Result")
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "operation",
                "Set Operation",
                "Which set view to emit",
                vec![
                    "summary",
                    "intersection",
                    "union",
                    "left-only",
                    "right-only",
                    "symmetric-diff",
                ],
                "summary",
            ),
            OptionSpec::bool_opt(
                "ignore_case",
                "Ignore Case",
                "Compare items case-insensitively",
                false,
            ),
            OptionSpec::bool_opt(
                "trim",
                "Trim Lines",
                "Trim leading and trailing whitespace on each line",
                true,
            ),
            OptionSpec::bool_opt(
                "ignore_empty",
                "Ignore Empty Lines",
                "Skip blank lines",
                true,
            ),
            OptionSpec::bool_opt(
                "sort",
                "Sort Output",
                "Sort resulting items alphabetically",
                true,
            ),
        ]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::pair(
            "alpha\nbeta\ngamma\ndelta\n",
            "beta\ndelta\nepsilon\nzeta\n",
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let (left_raw, right_raw) = extract_pair(input)?;
        let op = options.get_str("operation", "summary");
        let ignore_case = options.get_bool("ignore_case", false);
        let trim = options.get_bool("trim", true);
        let ignore_empty = options.get_bool("ignore_empty", true);
        let sort = options.get_bool("sort", true);

        let left_items = parse_list(&left_raw, trim, ignore_empty);
        let right_items = parse_list(&right_raw, trim, ignore_empty);

        let key_of = |s: &str| {
            if ignore_case {
                s.to_lowercase()
            } else {
                s.to_owned()
            }
        };

        let mut left_map: BTreeMap<String, String> = BTreeMap::new();
        let mut left_order: Vec<String> = Vec::new();
        for item in &left_items {
            let k = key_of(item);
            if !left_map.contains_key(&k) {
                left_map.insert(k.clone(), item.clone());
                left_order.push(k);
            }
        }

        let mut right_map: BTreeMap<String, String> = BTreeMap::new();
        let mut right_order: Vec<String> = Vec::new();
        for item in &right_items {
            let k = key_of(item);
            if !right_map.contains_key(&k) {
                right_map.insert(k.clone(), item.clone());
                right_order.push(k);
            }
        }

        let mut intersection: Vec<String> = left_order
            .iter()
            .filter(|k| right_map.contains_key(*k))
            .map(|k| left_map[k].clone())
            .collect();
        let mut left_only: Vec<String> = left_order
            .iter()
            .filter(|k| !right_map.contains_key(*k))
            .map(|k| left_map[k].clone())
            .collect();
        let mut right_only: Vec<String> = right_order
            .iter()
            .filter(|k| !left_map.contains_key(*k))
            .map(|k| right_map[k].clone())
            .collect();
        let mut union: Vec<String> = left_order
            .iter()
            .map(|k| left_map[k].clone())
            .chain(
                right_order
                    .iter()
                    .filter(|k| !left_map.contains_key(*k))
                    .map(|k| right_map[k].clone()),
            )
            .collect();
        let mut symmetric_diff: Vec<String> = left_only
            .iter()
            .cloned()
            .chain(right_only.iter().cloned())
            .collect();

        if sort {
            intersection.sort();
            left_only.sort();
            right_only.sort();
            union.sort();
            symmetric_diff.sort();
        }

        let rendered = match op {
            "intersection" => intersection.join("\n"),
            "union" => union.join("\n"),
            "left-only" => left_only.join("\n"),
            "right-only" => right_only.join("\n"),
            "symmetric-diff" => symmetric_diff.join("\n"),
            "summary" => format_summary(
                left_map.len(),
                right_map.len(),
                &intersection,
                &left_only,
                &right_only,
            ),
            other => {
                return Err(ToolError::InvalidOption {
                    key: "operation".to_owned(),
                    reason: format!("unsupported operation `{other}`"),
                });
            }
        };

        Ok(ToolOutput::with_structured(
            rendered,
            json!({
                "operation": op,
                "left_unique": left_map.len(),
                "right_unique": right_map.len(),
                "intersection_count": intersection.len(),
                "left_only_count": left_only.len(),
                "right_only_count": right_only.len(),
                "union_count": union.len(),
                "intersection": intersection,
                "left_only": left_only,
                "right_only": right_only,
                "union": union,
                "symmetric_diff": symmetric_diff,
            }),
        ))
    }
}

fn parse_list(raw: &str, trim: bool, ignore_empty: bool) -> Vec<String> {
    raw.lines()
        .filter_map(|line| {
            let s = if trim { line.trim() } else { line };
            if ignore_empty && s.is_empty() {
                None
            } else {
                Some(s.to_owned())
            }
        })
        .collect()
}

fn format_summary(
    left_n: usize,
    right_n: usize,
    intersection: &[String],
    left_only: &[String],
    right_only: &[String],
) -> String {
    let mut sections = vec![format!(
        "Left unique: {left_n} | Right unique: {right_n} | Common: {} | Left only: {} | Right only: {}",
        intersection.len(),
        left_only.len(),
        right_only.len()
    )];

    let push_section = |out: &mut Vec<String>, title: &str, items: &[String]| {
        out.push(String::new());
        out.push(format!("=== {title} ({}) ===", items.len()));
        if items.is_empty() {
            out.push("(none)".to_owned());
        } else {
            for item in items {
                out.push(item.clone());
            }
        }
    };

    push_section(&mut sections, "Intersection (A ∩ B)", intersection);
    push_section(&mut sections, "Left Only (A \\ B)", left_only);
    push_section(&mut sections, "Right Only (B \\ A)", right_only);
    sections.join("\n")
}
