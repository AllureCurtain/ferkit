//! Top-level `Render` implementation for [`FerKitWorkspace`] (title bar, locale popover, main shell).

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    h_flex, h_resizable, resizable_panel, v_flex, ActiveTheme as _, Icon, IconName, Sizable as _,
    TitleBar,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{
    ApplySmartDetect, ClearInput, CloseActiveTab, CloseCommandPalette, CopyOutput, MinimizeWindow,
    NewTab, NextTab, OpenInputFile, OpenSettings, PrevTab, RefreshClipboard, ResetEditorZoom,
    RunTool, SaveOutputFile, ToggleCommandPalette, ToggleSidebar, ToggleSoftWrap, ToggleTheme,
    ZoomInEditor, ZoomOutEditor, ZoomWindow,
};
use crate::i18n::Locale;
use crate::theme::{rope_metrics, shortcut_label};
use crate::views::command_palette::render_command_palette;
use crate::views::editor_pane::{render_editor_area, PaneMetrics};
use crate::views::pipeline_canvas::render_pipeline_canvas;
use crate::views::settings_modal::render_settings_modal;
use crate::views::sidebar::render_sidebar;
use crate::views::status_bar::render_status_bar;
use crate::views::tab_strip::{render_tab_strip, WorkspaceTabItem};
use crate::views::toolbar::render_toolbar;
use crate::views::ToolViewLayout;
use crate::workspace::options::default_options_for_tool;
use crate::workspace::FerKitWorkspace;

impl Render for FerKitWorkspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let locale = self.locale;
        let active_tool = self.registry.get(self.active_tool_id);
        let layout = self.active_layout();
        let (in_lang, out_lang) = self.current_highlighter_pair();
        let total_tools = self.registry.list().len();
        let favorites_snapshot = self.favorite_tools.clone();
        let recents_snapshot = self.recent_tools.clone();
        let favorites_count = favorites_snapshot.len();
        let active_sidebar_width = if self.sidebar_collapsed {
            0.0
        } else {
            self.sidebar_width
        };
        let available_toolbar_width =
            (f32::from(window.viewport_size().width) - active_sidebar_width).max(480.0);

        let active_options = active_tool
            .as_ref()
            .map(|t| {
                self.option_values
                    .get(self.active_tool_id)
                    .cloned()
                    .unwrap_or_else(|| default_options_for_tool(t.as_ref()))
            })
            .unwrap_or_default();

        let (p_lines, p_bytes) = rope_metrics(self.primary_input.read(cx).text());
        let (s_lines, s_bytes) = rope_metrics(self.secondary_input.read(cx).text());
        let (o_lines, o_bytes) = rope_metrics(self.output_editor.read(cx).text());

        let primary_metrics = PaneMetrics {
            lines: p_lines,
            bytes: p_bytes,
        };
        let secondary_metrics = PaneMetrics {
            lines: s_lines,
            bytes: s_bytes,
        };
        let output_metrics = PaneMetrics {
            lines: o_lines,
            bytes: o_bytes,
        };

        let banner_match = if self.clipboard_banner_visible {
            self.clipboard_match.as_ref()
        } else {
            None
        };

        let tab_items: Vec<WorkspaceTabItem> = self
            .tabs
            .iter()
            .map(|t| WorkspaceTabItem {
                tab_id: t.tab_id,
                target_id: t.target_id,
            })
            .collect();

        let main_body = if layout == ToolViewLayout::PipelineCanvas {
            let cli_cmd = self.pipeline_cli_command();
            let steps_snapshot = self.pipeline_steps.clone();
            let arg_inputs_snapshot = self.pipeline_arg_inputs.clone();
            let saved_recipes_snapshot = self.saved_recipes.clone();
            let traces_snapshot = self.pipeline_traces.clone();
            render_pipeline_canvas(
                &self.registry,
                &steps_snapshot,
                &arg_inputs_snapshot,
                &self.pipeline_tool_picker,
                &saved_recipes_snapshot,
                &self.pipeline_recipe_name_input,
                &traces_snapshot,
                self.pipeline_selected_step,
                &cli_cmd,
                self.pipeline_cli_copied,
                locale,
                self.editor_font_size,
                &self.primary_input,
                &self.output_editor,
                primary_metrics,
                output_metrics,
                cx,
            )
            .into_any_element()
        } else {
            let two_pane_default_labels = active_tool
                .as_ref()
                .map(|t| t.two_pane_labels())
                .unwrap_or(("Left Input", "Right Input", "Output"));
            render_editor_area(
                layout,
                self.active_tool_id,
                two_pane_default_labels,
                locale,
                self.soft_wrap,
                self.editor_font_size,
                self.split_ratio,
                available_toolbar_width,
                self.visual_preview.as_ref(),
                self.preview_mode_visual,
                &self.primary_input,
                &self.secondary_input,
                &self.output_editor,
                &self.diff_state,
                self.diff_mode,
                primary_metrics,
                secondary_metrics,
                output_metrics,
                self.last_diff_stats,
                self.is_running,
                self.last_error.as_deref(),
                self.regex_match_count,
                self.pending_binary_file.as_ref(),
                cx,
            )
            .into_any_element()
        };

        let theme_tip = locale.theme_tip(&shortcut_label("⇧D"));
        let sidebar_tip = locale.sidebar_toggle_tip(&shortcut_label("B"));
        let settings_tip = format!("{} ({})", locale.settings_title(), shortcut_label(","));
        let title_bar = TitleBar::new().child(
            h_flex()
                .w_full()
                .h_full()
                .items_center()
                .justify_between()
                .gap_3()
                .pr_2()
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(
                            div()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .child(
                                    Button::new("titlebar-sidebar-toggle")
                                        .ghost()
                                        .xsmall()
                                        .icon(if self.sidebar_collapsed {
                                            gpui_kit::assets::IconName::PanelLeftOpen
                                        } else {
                                            gpui_kit::assets::IconName::PanelLeftClose
                                        })
                                        .tooltip(sidebar_tip)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_sidebar(cx);
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_shrink_0()
                                .items_center()
                                .justify_center()
                                .size(px(20.0))
                                .rounded(px(5.0))
                                .bg(theme.primary)
                                .text_color(theme.primary_foreground)
                                .child(Icon::new(IconName::SquareTerminal).xsmall()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.foreground)
                                .child("FerKit"),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!(
                                    "{} · {}",
                                    locale.app_subtitle(),
                                    locale.offline_tools_mcp(total_tools)
                                )),
                        ),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_1()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .child(
                            Button::new("titlebar-locale-btn")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Globe)
                                .label(locale.native_name())
                                .tooltip(locale.language_tooltip())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_locale_menu(cx);
                                })),
                        )
                        .child(
                            Button::new("titlebar-theme-btn")
                                .ghost()
                                .xsmall()
                                .icon(if self.dark_mode {
                                    IconName::Sun
                                } else {
                                    IconName::Moon
                                })
                                .label(if self.dark_mode {
                                    locale.light_label()
                                } else {
                                    locale.dark_label()
                                })
                                .tooltip(theme_tip)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_theme(window, cx);
                                })),
                        )
                        .child(
                            Button::new("titlebar-settings-btn")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Settings)
                                .tooltip(settings_tip)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_settings(cx);
                                })),
                        ),
                ),
        );

        let locale_menu = if self.locale_menu_open {
            let mut items = v_flex()
                .w(px(176.0))
                .p_1()
                .gap_0p5()
                .rounded(px(8.0))
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .shadow_lg()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                });

            for candidate in Locale::ALL {
                let is_current = candidate == locale;
                items = items.child(
                    div()
                        .id(SharedString::from(format!(
                            "locale-opt-{}",
                            candidate.code()
                        )))
                        .flex()
                        .items_center()
                        .justify_between()
                        .w_full()
                        .px_2p5()
                        .py_1p5()
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .text_xs()
                        .when(is_current, |s| {
                            s.bg(theme.list_active)
                                .text_color(theme.foreground)
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(!is_current, |s| {
                            s.text_color(theme.foreground)
                                .hover(|h| h.bg(theme.list_hover))
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_locale(candidate, window, cx);
                        }))
                        .child(candidate.native_name())
                        .when(is_current, |s| s.child(Icon::new(IconName::Check).xsmall())),
                );
            }

            Some(
                div()
                    .id("locale-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.close_locale_menu(cx);
                        }),
                    )
                    .child(div().absolute().top(px(36.0)).right(px(12.0)).child(items)),
            )
        } else {
            None
        };

        div()
            .relative()
            .size_full()
            .bg(theme.background)
            .key_context("FerKit")
            .track_focus(&self.focus_handle)
            .on_drop::<ExternalPaths>(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.handle_external_paths_drop(paths.paths(), window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleCommandPalette, window, cx| {
                this.toggle_command_palette(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| {
                this.open_settings(cx);
            }))
            .on_action(cx.listener(|this, _: &CloseCommandPalette, window, cx| {
                this.close_command_palette(window, cx);
            }))
            .on_action(cx.listener(|this, _: &RunTool, window, cx| {
                this.trigger_execute_immediate(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleTheme, window, cx| {
                this.toggle_theme(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.toggle_sidebar(cx);
            }))
            .on_action(cx.listener(|this, _: &OpenInputFile, window, cx| {
                this.prompt_open_file(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SaveOutputFile, window, cx| {
                this.prompt_save_output(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ClearInput, window, cx| {
                this.clear_input(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewTab, window, cx| {
                this.open_new_tab(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseActiveTab, window, cx| {
                let id = this.active_tab_id;
                this.close_tab(id, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                this.activate_adjacent_tab(1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PrevTab, window, cx| {
                this.activate_adjacent_tab(-1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &RefreshClipboard, window, cx| {
                this.refresh_clipboard(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ApplySmartDetect, window, cx| {
                this.apply_clipboard_match(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CopyOutput, window, cx| {
                this.copy_output(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleSoftWrap, window, cx| {
                this.toggle_soft_wrap(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomInEditor, _, cx| {
                this.adjust_editor_font_size(1, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomOutEditor, _, cx| {
                this.adjust_editor_font_size(-1, cx);
            }))
            .on_action(cx.listener(|this, _: &ResetEditorZoom, _, cx| {
                this.reset_editor_font_size(cx);
            }))
            .on_action(cx.listener(|_, _: &MinimizeWindow, window, _| {
                window.minimize_window();
            }))
            .on_action(cx.listener(|_, _: &ZoomWindow, window, _| {
                window.zoom_window();
            }))
            .on_action(cx.listener(Self::handle_palette_next))
            .on_action(cx.listener(Self::handle_palette_prev))
            .on_action(cx.listener(Self::handle_palette_confirm))
            .child(
                v_flex()
                    .size_full()
                    .overflow_hidden()
                    .child(title_bar)
                    .child({
                        let workspace_column = v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .child(render_tab_strip(
                                &self.registry,
                                &tab_items,
                                self.active_tab_id,
                                locale,
                                cx,
                            ))
                            .child(render_toolbar(
                                active_tool.as_ref(),
                                layout,
                                locale,
                                self.soft_wrap,
                                self.editor_font_size,
                                available_toolbar_width,
                                &active_options,
                                &self.text_option_inputs,
                                &self.int_option_inputs,
                                &self.select_option_states,
                                banner_match,
                                self.auto_run,
                                self.is_running,
                                self.copied_feedback,
                                self.saved_feedback,
                                self.last_duration_ms,
                                self.last_error.as_deref(),
                                cx,
                            ))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .overflow_hidden()
                                    .child(main_body),
                            )
                            .child(render_status_bar(
                                self.active_tool_id,
                                in_lang,
                                out_lang,
                                primary_metrics,
                                output_metrics,
                                total_tools,
                                favorites_count,
                                self.dark_mode,
                                locale,
                                self.is_running,
                                self.last_duration_ms,
                                cx,
                            ));

                        if self.sidebar_collapsed {
                            h_flex()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .overflow_hidden()
                                .child(workspace_column)
                                .into_any_element()
                        } else {
                            let ws_weak = cx.weak_entity();
                            let sidebar_el = render_sidebar(
                                &self.registry,
                                self.active_tool_id,
                                &favorites_snapshot,
                                &recents_snapshot,
                                self.clipboard_match.as_ref(),
                                locale,
                                cx,
                            );
                            div()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .overflow_hidden()
                                .child(
                                    h_resizable("ferkit-main-shell-split")
                                        .on_resize(move |state, _, cx| {
                                            if let Some(first_width) =
                                                state.read(cx).sizes().first().copied()
                                            {
                                                let w = f32::from(first_width);
                                                let _ = ws_weak.update(cx, |ws, cx| {
                                                    ws.set_sidebar_width(w, cx);
                                                });
                                            }
                                        })
                                        .child(
                                            resizable_panel()
                                                .size(px(self.sidebar_width))
                                                .size_range(px(180.0)..px(420.0))
                                                .child(sidebar_el),
                                        )
                                        .child(resizable_panel().child(workspace_column)),
                                )
                                .into_any_element()
                        }
                    }),
            )
            .when_some(locale_menu, |root, overlay| root.child(overlay))
            .when(self.settings_open, |root| {
                let active_combo = self.active_hotkey_combo().to_owned();
                let hotkey_status = self.hotkey_status.clone();
                root.child(render_settings_modal(
                    locale,
                    self.dark_mode,
                    self.auto_detect_clipboard,
                    self.global_hotkey_enabled,
                    &active_combo,
                    &hotkey_status,
                    self.recent_tools.len(),
                    cx,
                ))
            })
            .when(self.palette_open, |root| {
                root.child(render_command_palette(
                    &self.palette_input,
                    &self.palette_scroll,
                    &self.palette_results,
                    &self.palette_highlights,
                    self.palette_selected,
                    locale,
                    cx,
                ))
            })
            .into_any_element()
    }
}
