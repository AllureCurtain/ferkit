//! Multi-tab workspace session management, tool selection, favorites, and theme persistence.

use std::collections::HashMap;
use std::path::PathBuf;

use ferkit_core::ToolOptions;
use gpui_kit::component::diff::DiffMode;
use gpui_kit::component::input::Rope;
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::*;

use crate::app::set_native_menus;
use crate::config::WorkspaceConfig;
use crate::i18n::Locale;
use crate::theme::{shortcut_label, PIPELINE_TARGET_ID};
use crate::views::editor_pane::DiffStats;
use crate::views::preview::parse_visual_preview;
use crate::workspace::options::default_options_map;
use crate::workspace::pipeline::build_pipeline_tool_choices;
use crate::workspace::samples::sample_input_for_tool;
use crate::workspace::FerKitWorkspace;

pub(crate) struct TabSession {
    pub(crate) tab_id: u64,
    pub(crate) target_id: &'static str,
    pub(crate) left_rope: Rope,
    pub(crate) right_rope: Rope,
    pub(crate) output_rope: Rope,
    pub(crate) pending_binary_file: Option<PathBuf>,
    pub(crate) option_values: HashMap<&'static str, ToolOptions>,
    pub(crate) last_error: Option<String>,
    pub(crate) last_diff_stats: Option<DiffStats>,
    pub(crate) last_duration_ms: Option<f64>,
}

impl FerKitWorkspace {
    pub(crate) fn persist_config(&self) {
        if !self.options.persist_config {
            return;
        }
        let cfg = WorkspaceConfig {
            dark_mode: self.dark_mode,
            auto_run: self.auto_run,
            active_target: self.active_tool_id.to_owned(),
            open_tabs: self.tabs.iter().map(|t| t.target_id.to_owned()).collect(),
            pipeline_steps: self.pipeline_steps.clone(),
            pipeline_step_args: self.pipeline_step_args.clone(),
            favorite_tools: self.favorite_tools.iter().map(|&s| s.to_owned()).collect(),
            locale: Some(self.locale.code().to_owned()),
            soft_wrap: self.soft_wrap,
            editor_font_size: self.editor_font_size,
            recent_tools: self.recent_tools.iter().map(|&s| s.to_owned()).collect(),
            saved_recipes: self.saved_recipes.clone(),
        };
        cfg.save();
    }

    pub(crate) fn record_recent_tool(&mut self, tool_id: &'static str) {
        if tool_id == PIPELINE_TARGET_ID || self.registry.get(tool_id).is_none() {
            return;
        }
        if let Some(pos) = self.recent_tools.iter().position(|&id| id == tool_id) {
            self.recent_tools.remove(pos);
        }
        self.recent_tools.insert(0, tool_id);
        self.recent_tools.truncate(8);
    }

    pub fn toggle_soft_wrap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.soft_wrap = !self.soft_wrap;
        let wrap = self.soft_wrap;
        self.primary_input.update(cx, |state, cx| {
            state.set_soft_wrap(wrap, window, cx);
        });
        self.secondary_input.update(cx, |state, cx| {
            state.set_soft_wrap(wrap, window, cx);
        });
        self.output_editor.update(cx, |state, cx| {
            state.set_soft_wrap(wrap, window, cx);
        });
        self.persist_config();
        cx.notify();
    }

    pub fn adjust_editor_font_size(&mut self, delta: i16, cx: &mut Context<Self>) {
        let next =
            (i16::try_from(self.editor_font_size).unwrap_or(13) + delta).clamp(10, 24) as u16;
        if next != self.editor_font_size {
            self.editor_font_size = next;
            self.persist_config();
            cx.notify();
        }
    }

    pub fn reset_editor_font_size(&mut self, cx: &mut Context<Self>) {
        if self.editor_font_size != 13 {
            self.editor_font_size = 13;
            self.persist_config();
            cx.notify();
        }
    }

    pub fn set_preview_mode_visual(&mut self, visual: bool, cx: &mut Context<Self>) {
        if self.preview_mode_visual != visual {
            self.preview_mode_visual = visual;
            cx.notify();
        }
    }

    pub fn toggle_favorite_tool(&mut self, tool_id: &'static str, cx: &mut Context<Self>) {
        if let Some(pos) = self.favorite_tools.iter().position(|&id| id == tool_id) {
            self.favorite_tools.remove(pos);
        } else if self.registry.get(tool_id).is_some() {
            self.favorite_tools.push(tool_id);
        }
        self.persist_config();
        cx.notify();
    }

    pub(crate) fn snapshot_current_tab(&mut self, cx: &App) {
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|t| t.tab_id == self.active_tab_id)
        {
            tab.target_id = self.active_tool_id;
            tab.left_rope = self.primary_input.read(cx).text().clone();
            tab.right_rope = self.secondary_input.read(cx).text().clone();
            tab.output_rope = self.output_editor.read(cx).text().clone();
            tab.pending_binary_file = self.pending_binary_file.clone();
            tab.option_values = self.option_values.clone();
            tab.last_error = self.last_error.clone();
            tab.last_diff_stats = self.last_diff_stats;
            tab.last_duration_ms = self.last_duration_ms;
        }
    }

    pub fn open_new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.snapshot_current_tab(cx);
        let tab_id = self.next_tab_id;
        self.next_tab_id += 1;
        let (sl, sr) = sample_input_for_tool("json-format");
        self.tabs.push(TabSession {
            tab_id,
            target_id: "json-format",
            left_rope: Rope::from_str(sl),
            right_rope: Rope::from_str(sr),
            output_rope: Rope::new(),
            pending_binary_file: None,
            option_values: default_options_map(&self.registry),
            last_error: None,
            last_diff_stats: None,
            last_duration_ms: None,
        });
        self.activate_tab(tab_id, window, cx);
    }

    pub fn activate_tab(&mut self, tab_id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab_id == tab_id {
            return;
        }
        self.snapshot_current_tab(cx);
        let Some(idx) = self.tabs.iter().position(|t| t.tab_id == tab_id) else {
            return;
        };

        // Cancel any in-flight work from the previous tab so its result cannot overwrite the new one.
        self.cancel_token.cancel();
        self.exec_generation = self.exec_generation.wrapping_add(1);
        self.is_running = false;

        self.active_tab_id = tab_id;
        self.active_tool_id = self.tabs[idx].target_id;
        self.pending_binary_file = self.tabs[idx].pending_binary_file.clone();
        self.option_values = self.tabs[idx].option_values.clone();
        self.last_error = self.tabs[idx].last_error.clone();
        self.last_diff_stats = self.tabs[idx].last_diff_stats;
        self.last_duration_ms = self.tabs[idx].last_duration_ms;
        self.copied_feedback = false;
        self.saved_feedback = false;

        let left_str = self.tabs[idx].left_rope.to_string();
        let right_str = self.tabs[idx].right_rope.to_string();
        let output_str = self.tabs[idx].output_rope.to_string();

        let svg_renderer = cx.svg_renderer();
        self.visual_preview = parse_visual_preview(self.active_tool_id, &output_str, &svg_renderer);
        self.clear_regex_highlights(cx);
        self.rebuild_option_inputs(window, cx);
        self.sync_editor_highlighters(cx);

        self.suppress_editor_autorun = true;
        self.primary_input.update(cx, |state, cx| {
            state.set_value(left_str, window, cx);
        });
        self.secondary_input.update(cx, |state, cx| {
            state.set_value(right_str, window, cx);
        });
        self.output_editor.update(cx, |state, cx| {
            state.set_value(output_str, window, cx);
        });
        self.suppress_editor_autorun = false;

        self.persist_config();
        if self.auto_run {
            self.trigger_execute_immediate(window, cx);
        } else {
            cx.notify();
        }
    }

    pub fn close_tab(&mut self, tab_id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() <= 1 {
            return;
        }
        let Some(idx) = self.tabs.iter().position(|t| t.tab_id == tab_id) else {
            return;
        };
        let was_active = self.active_tab_id == tab_id;
        self.tabs.remove(idx);

        if was_active {
            let next_idx = idx.min(self.tabs.len() - 1);
            let next_id = self.tabs[next_idx].tab_id;
            self.active_tab_id = 0;
            self.activate_tab(next_id, window, cx);
        } else {
            self.persist_config();
            cx.notify();
        }
    }

    pub fn activate_adjacent_tab(
        &mut self,
        delta: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let len = self.tabs.len();
        if len <= 1 {
            return;
        }
        let Some(cur) = self
            .tabs
            .iter()
            .position(|t| t.tab_id == self.active_tab_id)
        else {
            return;
        };
        let next_idx = (cur as isize + delta).rem_euclid(len as isize) as usize;
        let next_id = self.tabs[next_idx].tab_id;
        self.activate_tab(next_id, window, cx);
    }

    pub fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dark_mode = !self.dark_mode;
        Theme::change(
            if self.dark_mode {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            Some(window),
            cx,
        );
        self.persist_config();
        cx.notify();
    }

    pub fn toggle_locale_menu(&mut self, cx: &mut Context<Self>) {
        self.locale_menu_open = !self.locale_menu_open;
        cx.notify();
    }

    pub fn close_locale_menu(&mut self, cx: &mut Context<Self>) {
        if self.locale_menu_open {
            self.locale_menu_open = false;
            cx.notify();
        }
    }

    pub fn set_locale(&mut self, locale: Locale, window: &mut Window, cx: &mut Context<Self>) {
        self.locale = locale;
        self.locale_menu_open = false;
        gpui_kit::component::set_locale(locale.code());
        set_native_menus(locale, cx);
        window.set_window_title(&format!("FerKit — {}", locale.app_subtitle()));

        let open_hint = shortcut_label("O");
        let total_tools = self.registry.list().len();
        self.primary_input.update(cx, |state, cx| {
            state.set_placeholder(locale.input_placeholder(&open_hint), window, cx);
        });
        self.secondary_input.update(cx, |state, cx| {
            state.set_placeholder(locale.right_placeholder(), window, cx);
        });
        self.output_editor.update(cx, |state, cx| {
            state.set_placeholder(locale.output_placeholder(), window, cx);
        });
        self.palette_input.update(cx, |state, cx| {
            state.set_placeholder(locale.palette_placeholder(total_tools), window, cx);
        });
        self.pipeline_recipe_name_input.update(cx, |state, cx| {
            state.set_placeholder(locale.recipe_name_placeholder(), window, cx);
        });
        let choices = build_pipeline_tool_choices(&self.registry, locale);
        self.pipeline_tool_picker.update(cx, |state, cx| {
            state.set_items(choices, window, cx);
        });
        if let Some(bin_path) = self.pending_binary_file.clone() {
            let bytes_len = std::fs::metadata(&bin_path)
                .map(|m| m.len() as usize)
                .unwrap_or(0);
            let updated_placeholder =
                crate::workspace::io::format_binary_placeholder(locale, &bin_path, bytes_len);
            self.suppress_editor_autorun = true;
            self.primary_input.update(cx, |state, cx| {
                state.set_value(updated_placeholder, window, cx);
            });
            self.suppress_editor_autorun = false;
        }
        self.rebuild_option_inputs(window, cx);
        self.rebuild_pipeline_arg_inputs(window, cx);
        self.persist_config();
        cx.notify();
    }

    pub fn set_diff_mode(&mut self, mode: DiffMode, cx: &mut Context<Self>) {
        self.diff_mode = mode;
        self.diff_state.update(cx, |state, cx| {
            state.set_mode(mode, cx);
        });
        cx.notify();
    }

    pub fn set_auto_run(&mut self, enabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.auto_run = enabled;
        self.persist_config();
        if enabled {
            self.trigger_execute_immediate(window, cx);
        } else {
            cx.notify();
        }
    }

    pub fn select_tool(
        &mut self,
        target_id: &'static str,
        close_palette: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if target_id != PIPELINE_TARGET_ID && self.registry.get(target_id).is_none() {
            return;
        }
        let prev_tool_id = self.active_tool_id;
        let changed = prev_tool_id != target_id;
        self.active_tool_id = target_id;
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|t| t.tab_id == self.active_tab_id)
        {
            tab.target_id = target_id;
        }

        if close_palette {
            self.palette_open = false;
        }

        if changed {
            self.cancel_token.cancel();
            self.exec_generation = self.exec_generation.wrapping_add(1);
            self.is_running = false;
            self.last_error = None;
            self.last_diff_stats = None;
            self.last_duration_ms = None;
            self.visual_preview = None;
            self.copied_feedback = false;
            self.saved_feedback = false;
            self.record_recent_tool(target_id);
            self.clear_regex_highlights(cx);
            self.rebuild_option_inputs(window, cx);
            self.sync_editor_highlighters(cx);

            let (prev_sample_left, prev_sample_right) = sample_input_for_tool(prev_tool_id);
            let (sample_left, sample_right) = sample_input_for_tool(target_id);
            let target_is_two_pane = self
                .registry
                .get(target_id)
                .is_some_and(|t| t.is_two_pane());

            let replace_left = self.pending_binary_file.is_none() && {
                let rope = self.primary_input.read(cx).text();
                rope.len() == 0 || rope_equals_str(rope, prev_sample_left)
            };
            let replace_right = target_is_two_pane && !sample_right.is_empty() && {
                let rope = self.secondary_input.read(cx).text();
                rope.len() == 0
                    || rope_equals_str(rope, prev_sample_right)
                    || is_builtin_right_sample(rope)
            };

            self.suppress_editor_autorun = true;
            if replace_left {
                self.primary_input.update(cx, |state, cx| {
                    state.set_value(sample_left, window, cx);
                });
            }

            if replace_right {
                self.secondary_input.update(cx, |state, cx| {
                    state.set_value(sample_right, window, cx);
                });
            }

            if !self.auto_run {
                self.output_editor.update(cx, |state, cx| {
                    state.set_value("", window, cx);
                });
                self.diff_state.update(cx, |ds, cx| {
                    ds.set_files(Vec::new(), cx);
                });
            }
            self.suppress_editor_autorun = false;

            self.persist_config();
            if self.auto_run {
                self.trigger_execute_immediate(window, cx);
            } else {
                cx.notify();
            }
        } else if close_palette {
            cx.notify();
        }
    }
}

fn is_builtin_right_sample(rope: &Rope) -> bool {
    const TWO_PANE_IDS: &[&str] = &[
        "text-diff",
        "json-diff",
        "json-schema-validate",
        "json-patch-apply",
        "list-compare",
        "text-similarity",
        "sql-bind",
        "env-diff",
    ];
    TWO_PANE_IDS.iter().any(|&id| {
        let (_, sr) = sample_input_for_tool(id);
        !sr.is_empty() && rope_equals_str(rope, sr)
    })
}

/// Compares a potentially multi-chunk `Rope` against a `&str` without allocating.
fn rope_equals_str(rope: &Rope, expected: &str) -> bool {
    if rope.len() != expected.len() {
        return false;
    }
    let mut rest = expected.as_bytes();
    for chunk in rope.chunks() {
        let cb = chunk.as_bytes();
        if !rest.starts_with(cb) {
            return false;
        }
        rest = &rest[cb.len()..];
    }
    rest.is_empty()
}
