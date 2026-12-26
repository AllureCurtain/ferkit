//! Left category navigation sidebar grouped by `ferkit_core::ToolCategory`,
//! featuring pinned Favorites (`★`) and the Visual Recipe Pipeline entry.

use std::collections::HashSet;
use std::sync::Arc;

use ferkit_core::{DetectionMatch, Tool, ToolCategory};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::Locale;
use crate::theme::{category_icon, PIPELINE_TARGET_ID};
use crate::workspace::FerKitWorkspace;

// Keep the entire tool list out of the editor's per-frame layout and paint work.
pub(crate) struct Sidebar {
    workspace: WeakEntity<FerKitWorkspace>,
    rendered: Option<SidebarState>,
    collapsed_categories: HashSet<ToolCategory>,
    history_expanded: bool,
}

struct SidebarState {
    active: &'static str,
    favorites: Vec<&'static str>,
    recent: Vec<&'static str>,
    history_len: usize,
    history_head: Option<(String, u64, u64)>,
    detection: Option<(&'static str, f32)>,
    locale: Locale,
    dark: bool,
}

impl SidebarState {
    fn matches(&self, ws: &FerKitWorkspace) -> bool {
        let head = ws
            .execution_history
            .first()
            .map(|e| (e.tool_id.clone(), e.duration_ms, e.timestamp_secs));
        self.active == ws.active_tool_id
            && self.favorites == ws.favorite_tools
            && self.recent == ws.recent_tools
            && self.history_len == ws.execution_history.len()
            && self.history_head == head
            && self.detection
                == ws
                    .clipboard_match
                    .as_ref()
                    .map(|m| (m.tool_id, m.confidence))
            && self.locale == ws.locale
            && self.dark == ws.dark_mode
    }
}

impl Sidebar {
    pub(crate) fn new(workspace: &Entity<FerKitWorkspace>, cx: &mut Context<Self>) -> Self {
        cx.observe(workspace, |sidebar, ws, cx| {
            if sidebar
                .rendered
                .as_ref()
                .is_none_or(|s| !s.matches(ws.read(cx)))
            {
                cx.notify();
            }
        })
        .detach();
        Self {
            workspace: workspace.downgrade(),
            rendered: None,
            collapsed_categories: HashSet::new(),
            history_expanded: false,
        }
    }
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sidebar_weak = cx.weak_entity();
        let history_expanded = self.history_expanded;
        self.workspace
            .update(cx, |ws, cx| {
                self.rendered = Some(SidebarState {
                    active: ws.active_tool_id,
                    favorites: ws.favorite_tools.clone(),
                    recent: ws.recent_tools.clone(),
                    history_len: ws.execution_history.len(),
                    history_head: ws
                        .execution_history
                        .first()
                        .map(|e| (e.tool_id.clone(), e.duration_ms, e.timestamp_secs)),
                    detection: ws
                        .clipboard_match
                        .as_ref()
                        .map(|m| (m.tool_id, m.confidence)),
                    locale: ws.locale,
                    dark: ws.dark_mode,
                });
                render_sidebar(
                    ws,
                    &self.collapsed_categories,
                    history_expanded,
                    &sidebar_weak,
                    cx,
                )
                .into_any_element()
            })
            .unwrap_or_else(|_| Empty.into_any_element())
    }
}

fn render_sidebar(
    ws: &FerKitWorkspace,
    collapsed_categories: &HashSet<ToolCategory>,
    history_expanded: bool,
    sidebar_weak: &WeakEntity<Sidebar>,
    cx: &mut Context<FerKitWorkspace>,
) -> impl IntoElement {
    let registry = &ws.registry;
    let active_target_id = ws.active_tool_id;
    let favorites = &ws.favorite_tools;
    let recent_tools = &ws.recent_tools;
    let clipboard_match = ws.clipboard_match.as_ref();
    let locale = ws.locale;
    let theme = cx.theme().clone();
    let total_tools = registry.list().len();
    let grouped = registry.by_category();
    let is_pipeline_active = active_target_id == PIPELINE_TARGET_ID;

    let mut category_sections = v_flex()
        .id("sidebar-category-scroll")
        .gap_4()
        .flex_1()
        .overflow_y_scroll()
        .px_2()
        .pb_4()
        .child(
            // Featured CyberChef-style Visual Recipe Pipeline Composer
            v_flex()
                .gap_1()
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .px_2()
                        .py_0p5()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted_foreground)
                        .child(Icon::new(IconName::Network).xsmall())
                        .child(locale.workflows_recipes()),
                )
                .child(
                    div()
                        .id("sidebar-tool-pipeline")
                        .flex()
                        .items_center()
                        .justify_between()
                        .w_full()
                        .px_2()
                        .py_1p5()
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .text_sm()
                        .when(is_pipeline_active, |s| {
                            s.bg(theme.sidebar_accent)
                                .text_color(theme.sidebar_accent_foreground)
                                .font_weight(FontWeight::MEDIUM)
                        })
                        .when(!is_pipeline_active, |s| {
                            s.text_color(theme.sidebar_foreground)
                                .hover(|h| h.bg(theme.list_hover))
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.select_tool(PIPELINE_TARGET_ID, false, window, cx);
                        }))
                        .child(div().truncate().child(locale.recipe_pipeline_composer()))
                        .when(is_pipeline_active, |s| {
                            s.child(Icon::new(IconName::ChevronRight).xsmall())
                        }),
                ),
        );

    // Pinned Favorites section
    let pinned_tools: Vec<Arc<dyn Tool>> =
        favorites.iter().filter_map(|id| registry.get(id)).collect();
    if !pinned_tools.is_empty() {
        let mut fav_items = v_flex().gap_0p5();
        for tool in pinned_tools {
            fav_items = fav_items.child(render_tool_item(
                tool.as_ref(),
                active_target_id,
                true,
                "fav",
                locale,
                cx,
            ));
        }
        category_sections = category_sections.child(
            v_flex()
                .gap_1()
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .px_2()
                        .py_0p5()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted_foreground)
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1p5()
                                .child(Icon::new(IconName::StarFill).xsmall())
                                .child(locale.favorites_label(favorites.len())),
                        ),
                )
                .child(fav_items),
        );
    }

    // Collapsible Execution History section (collapsed by default)
    {
        let history_count = ws.execution_history.len();
        let toggle_history_sidebar = sidebar_weak.clone();
        let mut history_section = v_flex().gap_1().child(
            h_flex()
                .items_center()
                .justify_between()
                .gap_1()
                .px_2()
                .py_0p5()
                .child(
                    div()
                        .id("sidebar-history-header")
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap_1p5()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted_foreground)
                        .hover(|h| h.text_color(theme.foreground))
                        .on_click(move |_, _, cx| {
                            let _ = toggle_history_sidebar.update(cx, |sidebar, cx| {
                                sidebar.history_expanded = !sidebar.history_expanded;
                                cx.notify();
                            });
                        })
                        .child(
                            Icon::new(if history_expanded {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .xsmall(),
                        )
                        .child(div().truncate().child(locale.history_section()))
                        .child(
                            div()
                                .flex_shrink_0()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(theme.muted)
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!("{history_count}")),
                        ),
                )
                .when(history_count > 0, |row| {
                    row.child(
                        Button::new("sidebar-clear-history")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Delete)
                            .tooltip(locale.clear_history())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.clear_execution_history(cx);
                            })),
                    )
                }),
        );

        if history_expanded && history_count > 0 {
            let mut history_items = v_flex().gap_0p5();
            for (idx, entry) in ws.execution_history.iter().take(8).enumerate() {
                let display_name = registry
                    .get(&entry.tool_id)
                    .map(|t| locale.tool_name(t.id(), t.name()).to_owned())
                    .unwrap_or_else(|| entry.tool_id.clone());
                let duration_badge = format!("{} ms", entry.duration_ms);
                history_items = history_items.child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .w_full()
                        .px_2()
                        .py_1()
                        .rounded(px(6.0))
                        .text_color(theme.sidebar_foreground)
                        .hover(|h| h.bg(theme.list_hover))
                        .child(
                            div()
                                .id(SharedString::from(format!("sidebar-history-replay-{idx}")))
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .justify_between()
                                .gap_1p5()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.replay_history_entry(idx, window, cx);
                                }))
                                .child(div().min_w_0().truncate().text_xs().child(display_name))
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .px_1()
                                        .rounded(px(3.0))
                                        .bg(theme.secondary)
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(duration_badge),
                                ),
                        )
                        .child(
                            Button::new(SharedString::from(format!(
                                "sidebar-history-add-pipe-{idx}"
                            )))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Plus)
                            .tooltip(locale.add_to_pipeline_tip())
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.add_history_entry_to_pipeline(idx, window, cx);
                                },
                            )),
                        ),
                );
            }
            history_section = history_section.child(history_items);
        }

        category_sections = category_sections.child(history_section);
    }

    // Recently Used tools section (MRU order, capped at 8)
    let recent_resolved: Vec<Arc<dyn Tool>> = recent_tools
        .iter()
        .filter_map(|id| registry.get(id))
        .collect();
    if !recent_resolved.is_empty() {
        let recent_count = recent_resolved.len();
        let mut recent_items = v_flex().gap_0p5();
        for tool in recent_resolved {
            let is_fav = favorites.contains(&tool.id());
            recent_items = recent_items.child(render_tool_item(
                tool.as_ref(),
                active_target_id,
                is_fav,
                "recent",
                locale,
                cx,
            ));
        }
        category_sections = category_sections.child(
            v_flex()
                .gap_1()
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .px_2()
                        .py_0p5()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted_foreground)
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1p5()
                                .child(Icon::new(IconName::GalleryVerticalEnd).xsmall())
                                .child(locale.recents_label(recent_count)),
                        ),
                )
                .child(recent_items),
        );
    }

    for (category, tools) in grouped {
        let cat_icon = category_icon(category);
        let tool_count = tools.len();
        let is_collapsed = collapsed_categories.contains(&category);
        let toggle_sidebar = sidebar_weak.clone();

        let mut section = v_flex().gap_1().child(
            div()
                .id(SharedString::from(format!(
                    "sidebar-cat-header-{}",
                    category.slug()
                )))
                .flex()
                .items_center()
                .justify_between()
                .px_2()
                .py_0p5()
                .rounded(px(4.0))
                .cursor_pointer()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted_foreground)
                .hover(|h| h.bg(theme.list_hover).text_color(theme.foreground))
                .on_click(move |_, _, cx| {
                    let _ = toggle_sidebar.update(cx, |sidebar, cx| {
                        if !sidebar.collapsed_categories.remove(&category) {
                            sidebar.collapsed_categories.insert(category);
                        }
                        cx.notify();
                    });
                })
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .min_w_0()
                        .child(
                            Icon::new(if is_collapsed {
                                IconName::ChevronRight
                            } else {
                                IconName::ChevronDown
                            })
                            .xsmall(),
                        )
                        .child(Icon::new(cat_icon).xsmall())
                        .child(div().truncate().child(locale.category_name(category))),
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
                        .child(format!("{tool_count}")),
                ),
        );

        if !is_collapsed {
            let mut items = v_flex().gap_0p5();
            for tool in tools {
                let is_fav = favorites.contains(&tool.id());
                items = items.child(render_tool_item(
                    tool.as_ref(),
                    active_target_id,
                    is_fav,
                    "cat",
                    locale,
                    cx,
                ));
            }
            section = section.child(items);
        }

        category_sections = category_sections.child(section);
    }

    v_flex()
        .w_full()
        .h_full()
        .bg(theme.sidebar)
        .border_r_1()
        .border_color(theme.sidebar_border)
        .child(
            // Cmd+K quick search trigger
            div().flex_shrink_0().px_3().pt_3().pb_2p5().child(
                div()
                    .id("sidebar-search-trigger")
                    .flex()
                    .items_center()
                    .justify_between()
                    .w_full()
                    .px_2p5()
                    .py_1p5()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme.ring))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_command_palette(window, cx);
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(Icon::new(IconName::Search).xsmall())
                            .child(
                                div()
                                    .truncate()
                                    .child(locale.search_tools_hint(total_tools)),
                            ),
                    )
                    .child(Kbd::label(if cfg!(target_os = "macos") {
                        "⌘K"
                    } else {
                        "Ctrl+K"
                    })),
            ),
        )
        .child(render_detection_banner(clipboard_match, locale, cx))
        .child(category_sections)
}

fn render_tool_item(
    tool: &dyn Tool,
    active_tool_id: &'static str,
    is_favorite: bool,
    id_prefix: &'static str,
    locale: Locale,
    cx: &mut Context<FerKitWorkspace>,
) -> impl IntoElement {
    let theme = cx.theme().clone();
    let is_active = tool.id() == active_tool_id;
    let tool_id = tool.id();
    let display_name = locale.tool_name(tool.id(), tool.name());

    h_flex()
        .items_center()
        .justify_between()
        .gap_1()
        .w_full()
        .px_2()
        .py_1()
        .rounded(px(6.0))
        .when(is_active, |s| {
            s.bg(theme.sidebar_accent)
                .text_color(theme.sidebar_accent_foreground)
                .font_weight(FontWeight::MEDIUM)
        })
        .when(!is_active, |s| {
            s.text_color(theme.sidebar_foreground)
                .hover(|h| h.bg(theme.list_hover))
        })
        .child(
            div()
                .id(SharedString::from(format!(
                    "sidebar-{id_prefix}-tool-{tool_id}"
                )))
                .debug_selector(|| format!("sidebar-{id_prefix}-tool-{tool_id}"))
                .flex_1()
                .min_w_0()
                .py_0p5()
                .cursor_pointer()
                .text_sm()
                .truncate()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.select_tool(tool_id, false, window, cx);
                }))
                .child(display_name),
        )
        .child(
            Button::new(SharedString::from(format!(
                "sidebar-{id_prefix}-fav-{tool_id}"
            )))
            .ghost()
            .xsmall()
            .icon(if is_favorite {
                IconName::StarFill
            } else {
                IconName::Star
            })
            .tooltip(if is_favorite {
                locale.unpin_favorite_tip()
            } else {
                locale.pin_favorite_tip()
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_favorite_tool(tool_id, cx);
            })),
        )
}

fn render_detection_banner(
    clipboard_match: Option<&DetectionMatch>,
    locale: Locale,
    cx: &mut Context<FerKitWorkspace>,
) -> impl IntoElement {
    let theme = cx.theme().clone();

    div().flex_shrink_0().px_3().pb_3().child(
        v_flex()
            .gap_1p5()
            .p_2()
            .rounded(px(6.0))
            .border_1()
            .border_color(if clipboard_match.is_some() {
                theme.info
            } else {
                theme.sidebar_border
            })
            .bg(theme.background)
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.foreground)
                            .child(Icon::new(IconName::Inbox).xsmall())
                            .child(locale.smart_detect()),
                    )
                    .child(
                        Button::new("sidebar-refresh-clipboard")
                            .ghost()
                            .xsmall()
                            .icon(IconName::RefreshCw)
                            .tooltip(locale.refresh_clipboard_tip())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.refresh_clipboard(false, window, cx);
                            })),
                    ),
            )
            .child(match clipboard_match {
                Some(m) => {
                    let localized_name = locale.tool_name(m.tool_id, m.tool_name);
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .truncate()
                                .child(format!("{localized_name} ({:.0}%)", m.confidence * 100.0)),
                        )
                        .child(
                            Button::new("sidebar-apply-detected")
                                .outline()
                                .xsmall()
                                .label(locale.apply_clipboard())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.apply_clipboard_match(window, cx);
                                })),
                        )
                        .into_any_element()
                }
                None => div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(locale.clipboard_idle())
                    .into_any_element(),
            }),
    )
}
