//! Bottom workspace status bar displaying active tool ID, syntax highlighters, latency,
//! favorites count, MCP readiness, language quick switch, theme toggle, and shortcut hints.

use gpui_kit::component::{h_flex, ActiveTheme as _, Icon, IconName, Sizable as _};
use gpui_kit::*;

use crate::i18n::Locale;
use crate::theme::{format_bytes, PIPELINE_TARGET_ID};
use crate::views::editor_pane::PaneMetrics;
use crate::workspace::FerKitWorkspace;

pub struct StatusBarProps {
    pub active_target_id: &'static str,
    pub in_lang: &'static str,
    pub out_lang: &'static str,
    pub input_metrics: PaneMetrics,
    pub output_metrics: PaneMetrics,
    pub total_tools: usize,
    pub favorites_count: usize,
    pub dark_mode: bool,
    pub locale: Locale,
    pub is_running: bool,
    pub last_duration_ms: Option<f64>,
}

pub fn render_status_bar(
    props: &StatusBarProps,
    cx: &mut Context<FerKitWorkspace>,
) -> impl IntoElement {
    let &StatusBarProps {
        active_target_id,
        in_lang,
        out_lang,
        input_metrics,
        output_metrics,
        total_tools,
        favorites_count,
        dark_mode,
        locale,
        is_running,
        last_duration_ms,
    } = props;
    let theme = cx.theme().clone();
    let target_badge = if active_target_id == PIPELINE_TARGET_ID {
        "recipe-pipeline"
    } else {
        active_target_id
    };

    let timing_label = if is_running {
        locale.running_short().to_owned()
    } else if let Some(ms) = last_duration_ms {
        format!("{ms:.2} ms")
    } else {
        locale.idle_label().to_owned()
    };

    h_flex()
        .w_full()
        .h(px(26.0))
        .flex_shrink_0()
        .overflow_hidden()
        .items_center()
        .justify_between()
        .gap_3()
        .px_3()
        .border_t_1()
        .border_color(theme.border)
        .bg(theme.list_head)
        .text_xs()
        .text_color(theme.muted_foreground)
        .child(
            h_flex()
                .items_center()
                .gap_3()
                .min_w_0()
                .overflow_hidden()
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_1()
                        .text_color(theme.foreground)
                        .font_weight(FontWeight::MEDIUM)
                        .child(Icon::new(IconName::SquareTerminal).xsmall())
                        .child(target_badge),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .child(format!("{in_lang} → {out_lang}")),
                )
                .child(div().flex_shrink_0().child(locale.in_out_bytes(
                    &format_bytes(input_metrics.bytes),
                    &format_bytes(output_metrics.bytes),
                )))
                .child(div().flex_shrink_0().child(timing_label)),
        )
        .child(
            h_flex()
                .min_w_0()
                .overflow_hidden()
                .items_center()
                .gap_3()
                .child(div().min_w_0().truncate().child(locale.shortcut_hint()))
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_1()
                        .child(Icon::new(IconName::StarFill).xsmall())
                        .child(locale.pinned_count(favorites_count)),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_1()
                        .child(Icon::new(IconName::Bot).xsmall())
                        .child(locale.tools_mcp_count(total_tools)),
                )
                .child(
                    div()
                        .id("status-bar-locale-toggle")
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.list_hover).text_color(theme.foreground))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_locale_menu(cx);
                        }))
                        .child(Icon::new(IconName::Globe).xsmall())
                        .child(locale.short_badge()),
                )
                .child(
                    div()
                        .id("status-bar-theme-toggle")
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.list_hover).text_color(theme.foreground))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_theme(window, cx);
                        }))
                        .child(
                            Icon::new(if dark_mode {
                                IconName::Moon
                            } else {
                                IconName::Sun
                            })
                            .xsmall(),
                        )
                        .child(if dark_mode {
                            locale.dark_label()
                        } else {
                            locale.light_label()
                        }),
                ),
        )
}
