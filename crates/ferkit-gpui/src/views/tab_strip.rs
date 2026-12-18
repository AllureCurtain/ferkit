//! Multi-tab workspace bar with Pipeline shortcut and Dark / Light theme toggle.

use ferkit_core::ToolRegistry;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, ActiveTheme as _, Icon, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::Locale;
use crate::theme::{category_icon, shortcut_label, PIPELINE_TARGET_ID};
use crate::workspace::FerKitWorkspace;

pub struct WorkspaceTabItem {
    pub tab_id: u64,
    pub target_id: &'static str,
}

pub fn render_tab_strip(
    registry: &ToolRegistry,
    tabs: &[WorkspaceTabItem],
    active_tab_id: u64,
    locale: Locale,
    cx: &mut Context<FerKitWorkspace>,
) -> impl IntoElement {
    let theme = cx.theme().clone();
    let can_close = tabs.len() > 1;

    let mut tab_row = h_flex()
        .id("workspace-tab-scroll")
        .items_center()
        .gap_1()
        .flex_1()
        .min_w_0()
        .overflow_x_scroll();

    for tab in tabs {
        let is_active = tab.tab_id == active_tab_id;
        let tab_id = tab.tab_id;
        let (title, icon) = if tab.target_id == PIPELINE_TARGET_ID {
            (locale.recipe_pipeline_short(), IconName::Network)
        } else if let Some(tool) = registry.get(tab.target_id) {
            (
                locale.tool_name(tool.id(), tool.name()),
                category_icon(tool.category()),
            )
        } else {
            (tab.target_id, IconName::FileText)
        };

        tab_row = tab_row.child(
            h_flex()
                .id(SharedString::from(format!("workspace-tab-{tab_id}")))
                .flex_shrink_0()
                .items_center()
                .gap_1p5()
                .px_2p5()
                .py_1()
                .rounded(px(6.0))
                .border_1()
                .cursor_pointer()
                .text_xs()
                .when(is_active, |s| {
                    s.bg(theme.background)
                        .border_color(theme.border)
                        .text_color(theme.foreground)
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!is_active, |s| {
                    s.border_color(gpui_kit::transparent_black())
                        .text_color(theme.muted_foreground)
                        .hover(|h| h.bg(theme.list_hover).text_color(theme.foreground))
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.activate_tab(tab_id, window, cx);
                }))
                .child(Icon::new(icon).xsmall())
                .child(div().max_w(px(160.0)).truncate().child(title))
                .when(can_close, |s| {
                    s.child(
                        div()
                            .id(SharedString::from(format!("close-tab-{tab_id}")))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(16.0))
                            .rounded(px(4.0))
                            .hover(|h| h.bg(theme.muted))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_tab(tab_id, window, cx);
                            }))
                            .child(Icon::new(IconName::Close).xsmall()),
                    )
                }),
        );
    }

    let new_tab_tip = locale.new_tab_tip(&shortcut_label("T"));

    tab_row = tab_row.child(
        Button::new("workspace-new-tab")
            .ghost()
            .xsmall()
            .icon(IconName::Plus)
            .tooltip(new_tab_tip)
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_new_tab(window, cx);
            })),
    );

    h_flex()
        .w_full()
        .flex_shrink_0()
        .items_center()
        .justify_between()
        .gap_2()
        .px_3()
        .py_1p5()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.tab_bar)
        .child(tab_row)
        .child(
            h_flex().items_center().gap_1().flex_shrink_0().child(
                Button::new("workspace-open-pipeline")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Network)
                    .label(locale.pipeline_btn())
                    .tooltip(locale.pipeline_tip())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.select_tool(PIPELINE_TARGET_ID, false, window, cx);
                    })),
            ),
        )
}
