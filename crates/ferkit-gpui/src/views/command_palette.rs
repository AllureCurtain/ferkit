//! `Cmd+K` / `Ctrl+K` quick search palette backed by `nucleo-matcher` fuzzy search & match highlights.

use std::ops::Range;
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

/// Converts sorted Unicode scalar character indices into coalesced UTF-8 byte ranges
/// styled with `highlight` for GPUI's `StyledText::with_highlights`.
fn char_indices_to_highlights(
    text: &str,
    char_indices: &[u32],
    highlight: HighlightStyle,
) -> Vec<(Range<usize>, HighlightStyle)> {
    if char_indices.is_empty() || text.is_empty() {
        return Vec::new();
    }
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let mut next_idx = 0usize;
    for (ci, (byte_start, ch)) in text.char_indices().enumerate() {
        while next_idx < char_indices.len() && (char_indices[next_idx] as usize) < ci {
            next_idx += 1;
        }
        if next_idx >= char_indices.len() {
            break;
        }
        if char_indices[next_idx] as usize == ci {
            let byte_end = byte_start + ch.len_utf8();
            if let Some(last) = ranges.last_mut() {
                if last.end == byte_start {
                    last.end = byte_end;
                    continue;
                }
            }
            ranges.push(byte_start..byte_end);
        }
    }
    ranges.into_iter().map(|r| (r, highlight)).collect()
}

fn render_highlighted_text(
    text: &str,
    char_indices: &[u32],
    highlight: HighlightStyle,
) -> StyledText {
    let styled = StyledText::new(text.to_owned());
    let spans = char_indices_to_highlights(text, char_indices, highlight);
    if spans.is_empty() {
        styled
    } else {
        styled.with_highlights(spans)
    }
}

pub fn render_command_palette(
    input: &Entity<InputState>,
    scroll_handle: &UniformListScrollHandle,
    results: &[Arc<dyn Tool>],
    highlights: &[(Vec<u32>, Vec<u32>)],
    selected_index: usize,
    locale: Locale,
    cx: &mut Context<FerKitWorkspace>,
) -> impl IntoElement {
    let theme = cx.theme().clone();
    let match_style = HighlightStyle {
        color: Some(theme.primary),
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };

    let list_body: AnyElement = if results.is_empty() {
        div()
            .py_8()
            .text_center()
            .text_sm()
            .text_color(theme.muted_foreground)
            .child(locale.no_matching_tools())
            .into_any_element()
    } else {
        const ROW_HEIGHT: f32 = 52.0;
        let count = results.len();
        let list_h = (count as f32 * ROW_HEIGHT).min(360.0);
        let items: Vec<Arc<dyn Tool>> = results.to_vec();
        let item_highlights: Vec<(Vec<u32>, Vec<u32>)> = highlights.to_vec();
        let ws = cx.weak_entity();
        let item_theme = theme.clone();

        div()
            .w_full()
            .p_2()
            .child(
                uniform_list("command-palette-list", count, move |range, _, _| {
                    range
                        .map(|idx| {
                            let tool = &items[idx];
                            let is_selected = idx == selected_index;
                            let tool_id = tool.id();
                            let icon = category_icon(tool.category());
                            let name = locale.tool_name(tool.id(), tool.name());
                            let summary = locale.tool_summary(tool.id(), tool.summary());
                            let (name_indices, id_indices) = item_highlights
                                .get(idx)
                                .map(|(n, i)| (n.as_slice(), i.as_slice()))
                                .unwrap_or((&[], &[]));
                            let ws_click = ws.clone();

                            div()
                                .id(("palette-item", idx))
                                .h(px(ROW_HEIGHT))
                                .w_full()
                                .py_0p5()
                                .child(
                                    div()
                                        .size_full()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_3()
                                        .px_3()
                                        .rounded(px(6.0))
                                        .cursor_pointer()
                                        .when(is_selected, |s| {
                                            s.bg(item_theme.list_active)
                                                .border_1()
                                                .border_color(item_theme.list_active_border)
                                        })
                                        .when(!is_selected, |s| {
                                            s.hover(|h| h.bg(item_theme.list_hover))
                                        })
                                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                            let _ = ws_click.update(cx, |this, cx| {
                                                this.select_tool(tool_id, true, window, cx);
                                            });
                                        })
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_2p5()
                                                .flex_1()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .text_color(item_theme.muted_foreground)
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
                                                                        .font_weight(
                                                                            FontWeight::MEDIUM,
                                                                        )
                                                                        .text_color(
                                                                            item_theme.foreground,
                                                                        )
                                                                        .truncate()
                                                                        .child(
                                                                            render_highlighted_text(
                                                                                name,
                                                                                name_indices,
                                                                                match_style,
                                                                            ),
                                                                        ),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .flex_shrink_0()
                                                                        .text_xs()
                                                                        .text_color(
                                                                            item_theme
                                                                                .muted_foreground,
                                                                        )
                                                                        .child(
                                                                            render_highlighted_text(
                                                                                tool.id(),
                                                                                id_indices,
                                                                                match_style,
                                                                            ),
                                                                        ),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(
                                                                    item_theme.muted_foreground,
                                                                )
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
                                                .bg(item_theme.muted)
                                                .text_xs()
                                                .text_color(item_theme.muted_foreground)
                                                .child(locale.category_name(tool.category())),
                                        ),
                                )
                        })
                        .collect::<Vec<_>>()
                })
                .track_scroll(scroll_handle)
                .w_full()
                .h(px(list_h)),
            )
            .into_any_element()
    };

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
                .child(list_body)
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
