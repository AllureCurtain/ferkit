//! `Cmd+K` / `Ctrl+K` quick search palette backed by multilingual + `ToolRegistry::search()`.

use std::sync::Arc;

use ferkit_core::Tool;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::Locale;
use crate::theme::{category_icon, PALETTE_WIDTH};
use crate::workspace::FerKitWorkspace;

pub fn render_command_palette(
    input: &Entity<InputState>,
    scroll_handle: &ScrollHandle,
    results: &[Arc<dyn Tool>],
    selected_index: usize,
    locale: Locale,
    cx: &mut Context<FerKitWorkspace>,
) -> impl IntoElement {
    let theme = cx.theme().clone();

    let mut list = v_flex()
        .id("command-palette-scroll")
        .track_scroll(scroll_handle)
        .gap_0p5()
        .p_2()
        .max_h(px(360.0))
        .overflow_y_scroll();

    if results.is_empty() {
        list = list.child(
            div()
                .py_8()
                .text_center()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(locale.no_matching_tools()),
        );
    } else {
        for (idx, tool) in results.iter().enumerate() {
            let is_selected = idx == selected_index;
            let tool_id = tool.id();
            let icon = category_icon(tool.category());
            let name = locale.tool_name(tool.id(), tool.name());
            let summary = locale.tool_summary(tool.id(), tool.summary());

            list = list.child(
                div()
                    .id(SharedString::from(format!("palette-item-{tool_id}")))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .w_full()
                    .px_3()
                    .py_2()
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .when(is_selected, |s| {
                        s.bg(theme.list_active)
                            .border_1()
                            .border_color(theme.list_active_border)
                    })
                    .when(!is_selected, |s| s.hover(|h| h.bg(theme.list_hover)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_tool(tool_id, true, window, cx);
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2p5()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(theme.muted_foreground)
                                    .child(Icon::new(icon).small()),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_2()
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(theme.foreground)
                                                    .truncate()
                                                    .child(name),
                                            )
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                                    .child(tool.id()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .truncate()
                                            .child(summary),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .px_1p5()
                            .py_0p5()
                            .rounded(px(4.0))
                            .bg(theme.muted)
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(locale.category_name(tool.category())),
                    ),
            );
        }
    }

    // Backdrop + centered modal container
    div()
        .id("command-palette-backdrop")
        .key_context("FerKitPalette")
        .absolute()
        .inset_0()
        .flex()
        .justify_center()
        .items_start()
        .pt(px(88.0))
        .bg(hsla(0.0, 0.0, 0.0, 0.38))
        .on_click(cx.listener(|this, _, window, cx| {
            this.close_command_palette(window, cx);
        }))
        .child(
            div()
                .id("command-palette-card")
                .w(px(PALETTE_WIDTH))
                .max_w(relative(0.9))
                .rounded(px(10.0))
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .shadow_lg()
                .overflow_hidden()
                .on_click(|_, _, cx| {
                    cx.stop_propagation();
                })
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2p5()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(Icon::new(IconName::Search).small())
                        .child(div().flex_1().child(Input::new(input).appearance(false))),
                )
                .child(list)
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .py_2()
                        .border_t_1()
                        .border_color(theme.border)
                        .bg(theme.list_head)
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(
                            h_flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_1()
                                        .child(Kbd::label("↑↓"))
                                        .child(locale.palette_navigate()),
                                )
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_1()
                                        .child(Kbd::label("Enter"))
                                        .child(locale.palette_open()),
                                )
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_1()
                                        .child(Kbd::label("Esc"))
                                        .child(locale.palette_close()),
                                ),
                        )
                        .child(locale.palette_results(results.len())),
                ),
        )
}
