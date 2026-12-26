//! Dedicated interactive visual previews for developer tools:
//! - `regex-test`: virtualized match table with click-to-select match & capture group ranges
//! - `cron-explain`: one-click preset buttons, field breakdown pills, and upcoming UTC runs
//! - `file-compare`: virtualized binary hex diff list with Prev/Next navigation
//! - `code-diff` / `openapi-diff` / `yaml-diff`: virtualized structured change list with
//!   breaking-only filter and click-to-select left/right source ranges

use std::collections::HashSet;
use std::ops::Range;

use ferkit_core::ToolOutput;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::Value;

use crate::i18n::Locale;
use crate::theme::format_bytes;
use crate::workspace::FerKitWorkspace;

/// Parsed interactive preview model for developer-focused tools.
#[derive(Clone, Debug)]
pub enum DevInteractivePreview {
    RegexTable {
        pattern: String,
        match_count: usize,
        truncated: bool,
        matches: Vec<RegexMatchRow>,
    },
    CronBuilder {
        expression: String,
        dialect: String,
        normalized: String,
        fields: Vec<(String, String)>,
        upcoming_utc: Vec<String>,
    },
    HexCompare {
        equal: bool,
        different_bytes: u64,
        compared_bytes: u64,
        left_size: u64,
        right_size: u64,
        truncated: bool,
        ranges: Vec<HexDiffRange>,
    },
    StructuredChanges {
        tool_label: &'static str,
        supports_breaking_filter: bool,
        breaking_count: usize,
        total_changes: usize,
        items: Vec<StructuredChangeItem>,
    },
}

#[derive(Clone, Debug)]
pub struct RegexMatchRow {
    pub index: usize,
    pub text: String,
    pub start: usize,
    pub end: usize,
    pub groups: Vec<RegexCaptureGroup>,
}

#[derive(Clone, Debug)]
pub struct RegexCaptureGroup {
    pub label: String,
    pub text: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug)]
pub struct HexDiffRange {
    pub start: u64,
    pub end: u64,
    pub context_start: u64,
    pub left: String,
    pub right: String,
}

#[derive(Clone, Debug)]
pub struct StructuredChangeItem {
    pub kind: String,
    pub breaking: bool,
    pub title: String,
    pub detail: String,
    pub left_range: Option<Range<usize>>,
    pub right_range: Option<Range<usize>>,
}

/// Borrowed view props passed to [`render_dev_interactive_preview`].
pub struct DevViewProps<'a> {
    pub preview: &'a DevInteractivePreview,
    pub breaking_only: bool,
    pub active_hex_diff_index: usize,
    pub locale: Locale,
}

/// Parses structured output from `regex-test`, `cron-explain`, `file-compare`,
/// `code-diff`, `openapi-diff`, or `yaml-diff` into a [`DevInteractivePreview`].
pub fn parse_dev_interactive_preview(
    tool_id: &str,
    output: &ToolOutput,
) -> Option<DevInteractivePreview> {
    let structured = output.structured.as_ref()?;
    match tool_id {
        "regex-test" => parse_regex_preview(structured),
        "cron-explain" => parse_cron_preview(structured),
        "file-compare" => parse_hex_compare_preview(structured),
        "code-diff" => parse_code_diff_preview(structured),
        "openapi-diff" => parse_openapi_diff_preview(structured),
        "yaml-diff" => parse_yaml_diff_preview(structured),
        _ => None,
    }
}

/// Renders a [`DevInteractivePreview`] inside the output visual preview pane.
pub fn render_dev_interactive_preview(
    props: &DevViewProps<'_>,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    match props.preview {
        DevInteractivePreview::RegexTable {
            pattern,
            match_count,
            truncated,
            matches,
        } => render_regex_table(pattern, *match_count, *truncated, matches, props.locale, cx),
        DevInteractivePreview::CronBuilder {
            expression,
            dialect,
            normalized,
            fields,
            upcoming_utc,
        } => render_cron_builder(
            expression,
            dialect,
            normalized,
            fields,
            upcoming_utc,
            props.locale,
            cx,
        ),
        DevInteractivePreview::HexCompare {
            equal,
            different_bytes,
            compared_bytes,
            left_size,
            right_size,
            truncated,
            ranges,
        } => render_hex_compare(
            &HexCompareView {
                equal: *equal,
                different_bytes: *different_bytes,
                compared_bytes: *compared_bytes,
                left_size: *left_size,
                right_size: *right_size,
                truncated: *truncated,
                ranges,
                active_index: props.active_hex_diff_index,
            },
            props.locale,
            cx,
        ),
        DevInteractivePreview::StructuredChanges {
            tool_label,
            supports_breaking_filter,
            breaking_count,
            total_changes,
            items,
        } => render_structured_changes(
            &StructuredChangesView {
                tool_label,
                supports_breaking_filter: *supports_breaking_filter,
                breaking_count: *breaking_count,
                total_changes: *total_changes,
                items,
                breaking_only: props.breaking_only,
            },
            props.locale,
            cx,
        ),
    }
}

fn parse_regex_preview(v: &Value) -> Option<DevInteractivePreview> {
    let pattern = v.get("pattern")?.as_str()?.to_owned();
    let matches_arr = v.get("matches")?.as_array()?;
    let match_count = v
        .get("match_count")
        .and_then(Value::as_u64)
        .map_or(matches_arr.len(), |n| n as usize);
    let truncated = v.get("truncated").and_then(Value::as_bool).unwrap_or(false);

    let mut matches = Vec::with_capacity(matches_arr.len());
    for (idx, item) in matches_arr.iter().enumerate() {
        let Some(text) = item.get("match").and_then(Value::as_str) else {
            continue;
        };
        let start = item.get("start").and_then(Value::as_u64).unwrap_or(0) as usize;
        let end = item
            .get("end")
            .and_then(Value::as_u64)
            .unwrap_or(start as u64) as usize;

        let mut groups = Vec::new();
        if let Some(group_arr) = item.get("groups").and_then(Value::as_array) {
            for g in group_arr {
                let g_idx = g.get("index").and_then(Value::as_u64).unwrap_or(0);
                let label = g
                    .get("name")
                    .and_then(Value::as_str)
                    .map_or_else(|| format!("${g_idx}"), |name| format!("{name} (${g_idx})"));
                let g_text = g
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let g_start = g.get("start").and_then(Value::as_u64).unwrap_or(0) as usize;
                let g_end = g
                    .get("end")
                    .and_then(Value::as_u64)
                    .unwrap_or(g_start as u64) as usize;
                groups.push(RegexCaptureGroup {
                    label,
                    text: g_text,
                    start: g_start,
                    end: g_end,
                });
            }
        }

        matches.push(RegexMatchRow {
            index: idx + 1,
            text: text.to_owned(),
            start,
            end,
            groups,
        });
    }

    Some(DevInteractivePreview::RegexTable {
        pattern,
        match_count,
        truncated,
        matches,
    })
}

fn parse_cron_preview(v: &Value) -> Option<DevInteractivePreview> {
    let expression = v.get("expression")?.as_str()?.to_owned();
    let dialect = v
        .get("dialect")
        .and_then(Value::as_str)
        .unwrap_or("cron")
        .to_owned();
    let normalized = v
        .get("normalized_expression")
        .and_then(Value::as_str)
        .unwrap_or(&expression)
        .to_owned();
    let upcoming_utc = v
        .get("upcoming_utc")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect::<Vec<_>>();

    let raw_parts: Vec<&str> = expression.split_whitespace().collect();
    let labels: &[&str] = match raw_parts.len() {
        5 => &["MIN", "HOUR", "DOM", "MON", "DOW"],
        6 => &["SEC", "MIN", "HOUR", "DOM", "MON", "DOW"],
        7 => &["SEC", "MIN", "HOUR", "DOM", "MON", "DOW", "YEAR"],
        _ => &[],
    };
    let fields = raw_parts
        .iter()
        .zip(labels.iter())
        .map(|(val, label)| ((*label).to_owned(), (*val).to_owned()))
        .collect();

    Some(DevInteractivePreview::CronBuilder {
        expression,
        dialect,
        normalized,
        fields,
        upcoming_utc,
    })
}

fn parse_hex_compare_preview(v: &Value) -> Option<DevInteractivePreview> {
    let equal = v.get("equal")?.as_bool()?;
    let different_bytes = v
        .get("different_bytes")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let compared_bytes = v.get("compared_bytes").and_then(Value::as_u64).unwrap_or(0);
    let left_size = v.get("left_size").and_then(Value::as_u64).unwrap_or(0);
    let right_size = v.get("right_size").and_then(Value::as_u64).unwrap_or(0);
    let truncated = v.get("truncated").and_then(Value::as_bool).unwrap_or(false);
    let ranges_arr = v.get("ranges")?.as_array()?;

    let mut ranges = Vec::with_capacity(ranges_arr.len());
    for item in ranges_arr {
        let Some(start) = item.get("start").and_then(Value::as_u64) else {
            continue;
        };
        let end = item.get("end").and_then(Value::as_u64).unwrap_or(start);
        let context_start = item
            .get("context_start")
            .and_then(Value::as_u64)
            .unwrap_or(start);
        let left = item
            .get("left")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let right = item
            .get("right")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        ranges.push(HexDiffRange {
            start,
            end,
            context_start,
            left,
            right,
        });
    }

    Some(DevInteractivePreview::HexCompare {
        equal,
        different_bytes,
        compared_bytes,
        left_size,
        right_size,
        truncated,
        ranges,
    })
}

fn parse_code_diff_preview(v: &Value) -> Option<DevInteractivePreview> {
    let changes = v.get("changes")?.as_array()?;
    let total_changes = v
        .get("total_changes")
        .and_then(Value::as_u64)
        .map_or(changes.len(), |n| n as usize);

    let mut items = Vec::with_capacity(changes.len());
    for ch in changes {
        let kind = ch
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("modified")
            .to_owned();
        let left_obj = ch.get("left");
        let right_obj = ch.get("right");

        let left_range = parse_byte_range(left_obj);
        let right_range = parse_byte_range(right_obj);

        let left_start = left_range.as_ref().map_or(0, |r| r.start);
        let right_start = right_range.as_ref().map_or(0, |r| r.start);
        let left_text = left_obj
            .and_then(|o| o.get("text"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let right_text = right_obj
            .and_then(|o| o.get("text"))
            .and_then(Value::as_str)
            .unwrap_or_default();

        let title = format!("@{left_start} → {right_start}");
        let detail = format!(
            "{} → {}",
            compact_snippet(left_text, 48),
            compact_snippet(right_text, 48)
        );
        items.push(StructuredChangeItem {
            kind,
            breaking: false,
            title,
            detail,
            left_range,
            right_range,
        });
    }

    Some(DevInteractivePreview::StructuredChanges {
        tool_label: "AST",
        supports_breaking_filter: false,
        breaking_count: 0,
        total_changes,
        items,
    })
}

fn parse_openapi_diff_preview(v: &Value) -> Option<DevInteractivePreview> {
    let changes = v.get("changes")?.as_array()?;
    let total_changes = v
        .get("total_changes")
        .and_then(Value::as_u64)
        .map_or(changes.len(), |n| n as usize);
    let breaking_count = v
        .get("breaking_count")
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .unwrap_or_else(|| {
            changes
                .iter()
                .filter(|c| c.get("severity").and_then(Value::as_str) == Some("breaking"))
                .count()
        });

    let mut items = Vec::with_capacity(changes.len());
    for ch in changes {
        let rule_id = ch
            .get("rule_id")
            .and_then(Value::as_str)
            .unwrap_or("change")
            .to_owned();
        let breaking = ch.get("severity").and_then(Value::as_str) == Some("breaking");
        let method = ch.get("method").and_then(Value::as_str).unwrap_or_default();
        let path = ch.get("path").and_then(Value::as_str).unwrap_or_default();
        let pointer = ch
            .get("pointer")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let title = if method.is_empty() {
            path.to_owned()
        } else {
            format!("{method} {path}")
        };
        items.push(StructuredChangeItem {
            kind: rule_id,
            breaking,
            title,
            detail: pointer.to_owned(),
            left_range: None,
            right_range: None,
        });
    }

    Some(DevInteractivePreview::StructuredChanges {
        tool_label: "OpenAPI",
        supports_breaking_filter: true,
        breaking_count,
        total_changes,
        items,
    })
}

fn parse_yaml_diff_preview(v: &Value) -> Option<DevInteractivePreview> {
    let patch = v.get("patch")?.as_array()?;
    let total_changes = v
        .get("total_changes")
        .and_then(Value::as_u64)
        .map_or(patch.len(), |n| n as usize);

    let type_changes: HashSet<&str> = v
        .get("type_changes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();

    let mut items = Vec::with_capacity(patch.len());
    for op in patch {
        let kind = op
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("replace")
            .to_owned();
        let raw_path = op.get("path").and_then(Value::as_str).unwrap_or_default();
        let title = if raw_path.is_empty() {
            "/".to_owned()
        } else {
            raw_path.to_owned()
        };
        let breaking = type_changes.contains(raw_path);
        let detail = match op.get("value") {
            Some(val) => compact_snippet(&val.to_string(), 72),
            None => String::new(),
        };
        items.push(StructuredChangeItem {
            kind,
            breaking,
            title,
            detail,
            left_range: None,
            right_range: None,
        });
    }

    let breaking_count = items.iter().filter(|i| i.breaking).count();
    Some(DevInteractivePreview::StructuredChanges {
        tool_label: "YAML",
        supports_breaking_filter: breaking_count > 0,
        breaking_count,
        total_changes,
        items,
    })
}

fn parse_byte_range(obj: Option<&Value>) -> Option<Range<usize>> {
    let obj = obj?;
    let start = obj.get("start")?.as_u64()? as usize;
    let end = obj.get("end")?.as_u64()? as usize;
    Some(start..end.max(start))
}

fn compact_snippet(s: &str, max_chars: usize) -> String {
    let single_line = s.replace(['\r', '\n'], " ");
    let trimmed = single_line.trim();
    if trimmed.is_empty() {
        return "∅".to_owned();
    }
    let count = trimmed.chars().count();
    if count <= max_chars {
        trimmed.to_owned()
    } else {
        let prefix: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{prefix}…")
    }
}

fn with_alpha(c: Hsla, a: f32) -> Hsla {
    hsla(c.h, c.s, c.l, a)
}

fn render_regex_table(
    pattern: &str,
    match_count: usize,
    truncated: bool,
    matches: &[RegexMatchRow],
    locale: Locale,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let theme = cx.theme().clone();
    let summary_text = if truncated {
        format!("{match_count}+")
    } else {
        match_count.to_string()
    };

    let header = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap_2()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .min_w_0()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .child(locale.ui("regex_matches_title")),
                )
                .child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(4.0))
                        .bg(with_alpha(theme.primary, 0.16))
                        .text_color(theme.primary)
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(summary_text),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .truncate()
                .child(format!("/{}/", compact_snippet(pattern, 48))),
        );

    if matches.is_empty() {
        return v_flex()
            .size_full()
            .bg(theme.background)
            .child(header)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(locale.ui("regex_no_matches")),
            )
            .into_any_element();
    }

    let col_header = h_flex()
        .w_full()
        .px_3()
        .py_1()
        .gap_3()
        .border_b_1()
        .border_color(theme.border)
        .bg(with_alpha(theme.secondary, 0.5))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.muted_foreground)
        .child(div().w(px(36.0)).child("#"))
        .child(div().w(px(88.0)).child(locale.ui("regex_col_range")))
        .child(div().flex_1().child(locale.ui("regex_col_match")));

    let rows = matches.to_vec();
    let ws = cx.weak_entity();
    let list_theme = theme.clone();
    let list = uniform_list("dev-regex-matches-list", rows.len(), move |range, _, _| {
        range
            .map(|idx| {
                let row = &rows[idx];
                let ws_row = ws.clone();
                let full_range = row.start..row.end;
                let mut group_pills = h_flex().items_center().gap_1().overflow_hidden();
                for (g_idx, g) in row.groups.iter().take(4).enumerate() {
                    let ws_g = ws.clone();
                    let g_range = g.start..g.end;
                    let pill_label = format!("{}={}", g.label, compact_snippet(&g.text, 18));
                    group_pills = group_pills.child(
                        div()
                            .id(("regex-group-pill", idx * 16 + g_idx))
                            .px_1p5()
                            .py_0p5()
                            .rounded(px(4.0))
                            .bg(with_alpha(list_theme.primary, 0.14))
                            .text_color(list_theme.primary)
                            .text_xs()
                            .cursor_pointer()
                            .hover(|h| h.bg(with_alpha(list_theme.primary, 0.24)))
                            .on_click(move |_, window, cx| {
                                let _ = ws_g.update(cx, |ws, cx| {
                                    ws.select_primary_range(g_range.clone(), window, cx);
                                });
                            })
                            .child(pill_label),
                    );
                }

                h_flex()
                    .id(("regex-match-row", idx))
                    .h(px(30.0))
                    .w_full()
                    .px_3()
                    .gap_3()
                    .items_center()
                    .border_b_1()
                    .border_color(with_alpha(list_theme.border, 0.5))
                    .cursor_pointer()
                    .hover(|h| h.bg(with_alpha(list_theme.secondary, 0.7)))
                    .on_click(move |_, window, cx| {
                        let _ = ws_row.update(cx, |ws, cx| {
                            ws.select_primary_range(full_range.clone(), window, cx);
                        });
                    })
                    .child(
                        div()
                            .w(px(36.0))
                            .text_xs()
                            .text_color(list_theme.muted_foreground)
                            .child(format!("#{}", row.index)),
                    )
                    .child(
                        div()
                            .w(px(88.0))
                            .text_xs()
                            .text_color(list_theme.muted_foreground)
                            .child(format!("{}..{}", row.start, row.end)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(list_theme.foreground)
                            .truncate()
                            .child(compact_snippet(&row.text, 64)),
                    )
                    .when(!row.groups.is_empty(), |el| el.child(group_pills))
                    .into_any_element()
            })
            .collect::<Vec<_>>()
    })
    .flex_1()
    .size_full();

    v_flex()
        .size_full()
        .bg(theme.background)
        .child(header)
        .child(col_header)
        .child(list)
        .into_any_element()
}

fn render_cron_builder(
    expression: &str,
    dialect: &str,
    normalized: &str,
    fields: &[(String, String)],
    upcoming_utc: &[String],
    locale: Locale,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let theme = cx.theme().clone();

    let presets: [(&'static str, &'static str); 5] = [
        ("cron_every_min", "* * * * *"),
        ("cron_hourly", "0 * * * *"),
        ("cron_daily", "0 0 * * *"),
        ("cron_weekdays", "0 9 * * 1-5"),
        ("cron_weekly", "0 0 * * 0"),
    ];

    let mut preset_row = h_flex().items_center().flex_wrap().gap_1p5();
    for (idx, (key, expr)) in presets.into_iter().enumerate() {
        let active = expression.trim() == expr;
        let btn = Button::new(("cron-preset-btn", idx))
            .xsmall()
            .label(locale.ui(key))
            .on_click(cx.listener(move |ws, _, window, cx| {
                ws.apply_primary_input_text(expr.to_owned(), window, cx);
            }));
        let btn = if active { btn.primary() } else { btn.ghost() };
        preset_row = preset_row.child(btn);
    }

    let mut field_row = h_flex().items_center().flex_wrap().gap_2();
    for (label, val) in fields {
        field_row = field_row.child(
            v_flex()
                .px_2p5()
                .py_1p5()
                .rounded(px(6.0))
                .border_1()
                .border_color(theme.border)
                .bg(theme.secondary)
                .items_center()
                .gap_0p5()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(label.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.foreground)
                        .child(val.clone()),
                ),
        );
    }

    let mut runs_list = v_flex().w_full().gap_1();
    for (idx, ts) in upcoming_utc.iter().enumerate() {
        runs_list = runs_list.child(
            h_flex()
                .w_full()
                .px_2p5()
                .py_1()
                .rounded(px(6.0))
                .bg(with_alpha(theme.secondary, 0.6))
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("#{}", idx + 1)),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.foreground)
                        .child(ts.clone()),
                ),
        );
    }

    v_flex()
        .id("dev-cron-builder-scroll")
        .size_full()
        .overflow_y_scroll()
        .p_4()
        .gap_4()
        .bg(theme.background)
        .child(
            v_flex()
                .gap_1p5()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted_foreground)
                        .child(locale.ui("cron_presets_title")),
                )
                .child(preset_row),
        )
        .child(
            v_flex()
                .p_3()
                .gap_2()
                .rounded(px(8.0))
                .border_1()
                .border_color(theme.border)
                .bg(with_alpha(theme.secondary, 0.35))
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.foreground)
                                .child(expression.to_owned()),
                        )
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(with_alpha(theme.primary, 0.16))
                                .text_color(theme.primary)
                                .text_xs()
                                .child(dialect.to_owned()),
                        ),
                )
                .when(!fields.is_empty(), |el| el.child(field_row))
                .when(normalized != expression, |el| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("Quartz: {normalized}")),
                    )
                }),
        )
        .child(
            v_flex()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted_foreground)
                        .child(format!(
                            "{} ({})",
                            locale.ui("cron_next_runs"),
                            upcoming_utc.len()
                        )),
                )
                .child(runs_list),
        )
        .into_any_element()
}

struct HexCompareView<'a> {
    equal: bool,
    different_bytes: u64,
    compared_bytes: u64,
    left_size: u64,
    right_size: u64,
    truncated: bool,
    ranges: &'a [HexDiffRange],
    active_index: usize,
}

fn render_hex_compare(
    view: &HexCompareView<'_>,
    locale: Locale,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let &HexCompareView {
        equal,
        different_bytes,
        compared_bytes,
        left_size,
        right_size,
        truncated,
        ranges,
        active_index,
    } = view;
    let theme = cx.theme().clone();
    let count = ranges.len();
    let clamped = if count == 0 {
        0
    } else {
        active_index.min(count - 1)
    };
    let prev_idx = clamped.saturating_sub(1);
    let next_idx = if count == 0 {
        0
    } else {
        (clamped + 1).min(count - 1)
    };

    let stats = format!(
        "{different_bytes} / {compared_bytes} B · L {} · R {}{}",
        format_bytes(left_size as usize),
        format_bytes(right_size as usize),
        if truncated { " …" } else { "" }
    );

    let toolbar = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .flex_wrap()
        .gap_2()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .child(locale.ui("hex_diff_title")),
                )
                .when(count > 0, |el| {
                    el.child(
                        Button::new("hex-diff-prev-btn")
                            .xsmall()
                            .ghost()
                            .disabled(clamped == 0)
                            .label(locale.ui("hex_prev_diff"))
                            .on_click(cx.listener(move |ws, _, _, cx| {
                                ws.set_active_hex_diff_index(prev_idx, cx);
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("{} / {count}", clamped + 1)),
                    )
                    .child(
                        Button::new("hex-diff-next-btn")
                            .xsmall()
                            .ghost()
                            .disabled(clamped + 1 >= count)
                            .label(locale.ui("hex_next_diff"))
                            .on_click(cx.listener(move |ws, _, _, cx| {
                                ws.set_active_hex_diff_index(next_idx, cx);
                            })),
                    )
                }),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(stats),
        );

    if equal || ranges.is_empty() {
        return v_flex()
            .size_full()
            .bg(theme.background)
            .child(toolbar)
            .child(
                div().flex_1().flex().items_center().justify_center().child(
                    div()
                        .px_3()
                        .py_1p5()
                        .rounded(px(6.0))
                        .bg(with_alpha(theme.success, 0.16))
                        .text_color(theme.success)
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(locale.ui("hex_equal")),
                ),
            )
            .into_any_element();
    }

    let rows = ranges.to_vec();
    let ws = cx.weak_entity();
    let list_theme = theme.clone();
    let list = uniform_list("dev-hex-diff-list", rows.len(), move |range, _, _| {
        range
            .map(|idx| {
                let r = &rows[idx];
                let active = idx == clamped;
                let ws_click = ws.clone();
                h_flex()
                    .id(("hex-diff-row", idx))
                    .h(px(32.0))
                    .w_full()
                    .px_3()
                    .gap_3()
                    .items_center()
                    .border_b_1()
                    .border_color(with_alpha(list_theme.border, 0.5))
                    .when(active, |el| el.bg(with_alpha(list_theme.primary, 0.14)))
                    .cursor_pointer()
                    .hover(|h| h.bg(with_alpha(list_theme.secondary, 0.7)))
                    .on_click(move |_, _, cx| {
                        let _ = ws_click.update(cx, |ws, cx| {
                            ws.set_active_hex_diff_index(idx, cx);
                        });
                    })
                    .child(
                        div()
                            .w(px(210.0))
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if active {
                                list_theme.primary
                            } else {
                                list_theme.muted_foreground
                            })
                            .child(format!(
                                "@{:08X}..{:08X} [{:08X}]",
                                r.start, r.end, r.context_start
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(list_theme.danger)
                            .truncate()
                            .child(r.left.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(list_theme.muted_foreground)
                            .child("|"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(list_theme.success)
                            .truncate()
                            .child(r.right.clone()),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>()
    })
    .flex_1()
    .size_full();

    v_flex()
        .size_full()
        .bg(theme.background)
        .child(toolbar)
        .child(list)
        .into_any_element()
}

struct StructuredChangesView<'a> {
    tool_label: &'static str,
    supports_breaking_filter: bool,
    breaking_count: usize,
    total_changes: usize,
    items: &'a [StructuredChangeItem],
    breaking_only: bool,
}

fn render_structured_changes(
    view: &StructuredChangesView<'_>,
    locale: Locale,
    cx: &mut Context<FerKitWorkspace>,
) -> AnyElement {
    let &StructuredChangesView {
        tool_label,
        supports_breaking_filter,
        breaking_count,
        total_changes,
        items,
        breaking_only,
    } = view;
    let theme = cx.theme().clone();
    let visible: Vec<StructuredChangeItem> = items
        .iter()
        .filter(|it| !supports_breaking_filter || !breaking_only || it.breaking)
        .cloned()
        .collect();

    let toolbar = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .flex_wrap()
        .gap_2()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(4.0))
                        .bg(theme.background)
                        .text_color(theme.muted_foreground)
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tool_label),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .child(format!("{} ({total_changes})", locale.ui("changes_title"))),
                )
                .when(breaking_count > 0, |el| {
                    el.child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded(px(4.0))
                            .bg(with_alpha(theme.danger, 0.16))
                            .text_color(theme.danger)
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{breaking_count} breaking")),
                    )
                }),
        )
        .when(supports_breaking_filter, |el| {
            let btn = Button::new("structured-changes-breaking-toggle")
                .xsmall()
                .label(if breaking_only {
                    locale.ui("changes_breaking_only")
                } else {
                    locale.ui("changes_all")
                })
                .on_click(cx.listener(|ws, _, _, cx| {
                    ws.toggle_breaking_only_filter(cx);
                }));
            let btn = if breaking_only {
                btn.primary()
            } else {
                btn.ghost()
            };
            el.child(btn)
        });

    if visible.is_empty() {
        return v_flex()
            .size_full()
            .bg(theme.background)
            .child(toolbar)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(locale.ui("changes_none")),
            )
            .into_any_element();
    }

    let ws = cx.weak_entity();
    let list_theme = theme.clone();
    let list = uniform_list(
        "dev-structured-changes-list",
        visible.len(),
        move |range, _, _| {
            range
                .map(|idx| {
                    let item = &visible[idx];
                    let has_jump = item.left_range.is_some() || item.right_range.is_some();
                    let badge_color =
                        if item.breaking || matches!(item.kind.as_str(), "removed" | "remove") {
                            list_theme.danger
                        } else if matches!(item.kind.as_str(), "added" | "add") {
                            list_theme.success
                        } else {
                            list_theme.primary
                        };

                    let ws_click = ws.clone();
                    let left_r = item.left_range.clone();
                    let right_r = item.right_range.clone();

                    h_flex()
                        .id(("structured-change-row", idx))
                        .h(px(30.0))
                        .w_full()
                        .px_3()
                        .gap_2p5()
                        .items_center()
                        .border_b_1()
                        .border_color(with_alpha(list_theme.border, 0.5))
                        .when(has_jump, |el| {
                            el.cursor_pointer()
                                .hover(|h| h.bg(with_alpha(list_theme.secondary, 0.7)))
                                .on_click(move |_, window, cx| {
                                    let _ = ws_click.update(cx, |ws, cx| {
                                        ws.select_pair_ranges(
                                            left_r.clone(),
                                            right_r.clone(),
                                            window,
                                            cx,
                                        );
                                    });
                                })
                        })
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(with_alpha(badge_color, 0.16))
                                .text_color(badge_color)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(item.kind.clone()),
                        )
                        .child(
                            div()
                                .w(px(176.0))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(list_theme.foreground)
                                .truncate()
                                .child(item.title.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(list_theme.muted_foreground)
                                .truncate()
                                .child(item.detail.clone()),
                        )
                        .into_any_element()
                })
                .collect::<Vec<_>>()
        },
    )
    .flex_1()
    .size_full();

    v_flex()
        .size_full()
        .bg(theme.background)
        .child(toolbar)
        .child(list)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferkit_core::{CancellationToken, ToolInput, ToolOptions, ToolRegistry};

    #[std::prelude::v1::test]
    fn parses_regex_test_output() {
        let reg = ToolRegistry::with_builtin_tools();
        let tool = reg.get("regex-test").unwrap();
        let mut opts = ToolOptions::new();
        opts.insert(
            "pattern",
            ferkit_core::OptionValue::Text(r"([a-z]+)-(\d+)".to_owned()),
        );
        let out = tool
            .execute(
                &ToolInput::from_text("alpha-10\nbeta-20\n"),
                &opts,
                &CancellationToken::new(),
            )
            .unwrap();
        let Some(DevInteractivePreview::RegexTable {
            match_count,
            matches,
            ..
        }) = parse_dev_interactive_preview("regex-test", &out)
        else {
            panic!("expected RegexTable preview");
        };
        assert_eq!(match_count, 2);
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].text, "alpha-10");
        assert_eq!(matches[0].groups.len(), 2);
    }

    #[std::prelude::v1::test]
    fn parses_cron_explain_output() {
        let reg = ToolRegistry::with_builtin_tools();
        let tool = reg.get("cron-explain").unwrap();
        let out = tool
            .execute(
                &ToolInput::from_text("*/15 * * * *"),
                &ToolOptions::new(),
                &CancellationToken::new(),
            )
            .unwrap();
        let Some(DevInteractivePreview::CronBuilder {
            expression,
            fields,
            upcoming_utc,
            ..
        }) = parse_dev_interactive_preview("cron-explain", &out)
        else {
            panic!("expected CronBuilder preview");
        };
        assert_eq!(expression, "*/15 * * * *");
        assert_eq!(fields.len(), 5);
        assert!(!upcoming_utc.is_empty());
    }

    #[std::prelude::v1::test]
    fn parses_file_compare_output() {
        let reg = ToolRegistry::with_builtin_tools();
        let tool = reg.get("file-compare").unwrap();
        let out = tool
            .execute(
                &ToolInput::from_pair(
                    "data:application/octet-stream;base64,AP8Q",
                    "data:application/octet-stream;base64,AAAQIA==",
                ),
                &ToolOptions::new(),
                &CancellationToken::new(),
            )
            .unwrap();
        let Some(DevInteractivePreview::HexCompare {
            equal,
            different_bytes,
            ranges,
            ..
        }) = parse_dev_interactive_preview("file-compare", &out)
        else {
            panic!("expected HexCompare preview");
        };
        assert!(!equal);
        assert!(different_bytes >= 2);
        assert!(!ranges.is_empty());
    }

    #[std::prelude::v1::test]
    fn parses_code_openapi_and_yaml_diff_outputs() {
        let reg = ToolRegistry::with_builtin_tools();

        let code_out = reg
            .get("code-diff")
            .unwrap()
            .execute(
                &ToolInput::from_pair("fn f(){g(1);}", "fn f() { g(2); }"),
                &ToolOptions::new(),
                &CancellationToken::new(),
            )
            .unwrap();
        let Some(DevInteractivePreview::StructuredChanges { items, .. }) =
            parse_dev_interactive_preview("code-diff", &code_out)
        else {
            panic!("expected StructuredChanges for code-diff");
        };
        assert!(!items.is_empty());
        assert!(items[0].left_range.is_some());
        assert!(items[0].right_range.is_some());

        let openapi_out = reg
            .get("openapi-diff")
            .unwrap()
            .execute(
                &ToolInput::from_pair(
                    "openapi: 3.0.3\npaths:\n  /pets:\n    get:\n      responses:\n        '200': {description: OK}",
                    "openapi: 3.1.0\npaths: {}",
                ),
                &ToolOptions::new(),
                &CancellationToken::new(),
            )
            .unwrap();
        let Some(DevInteractivePreview::StructuredChanges {
            supports_breaking_filter,
            breaking_count,
            items: api_items,
            ..
        }) = parse_dev_interactive_preview("openapi-diff", &openapi_out)
        else {
            panic!("expected StructuredChanges for openapi-diff");
        };
        assert!(supports_breaking_filter);
        assert_eq!(breaking_count, 1);
        assert_eq!(api_items.len(), 1);

        let yaml_out = reg
            .get("yaml-diff")
            .unwrap()
            .execute(
                &ToolInput::from_pair("a: 1", "a: '1'"),
                &ToolOptions::new(),
                &CancellationToken::new(),
            )
            .unwrap();
        let Some(DevInteractivePreview::StructuredChanges {
            breaking_count: yaml_breaking,
            items: yaml_items,
            ..
        }) = parse_dev_interactive_preview("yaml-diff", &yaml_out)
        else {
            panic!("expected StructuredChanges for yaml-diff");
        };
        assert_eq!(yaml_breaking, 1);
        assert_eq!(yaml_items.len(), 1);
    }
}
