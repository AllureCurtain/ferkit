//! Multi-tab workspace session management, tool selection, favorites, and theme persistence.

use std::collections::HashMap;

use ferkit_core::{ToolOptions, ToolRegistry};
use global_hotkey::GlobalHotKeyEvent;
use gpui_kit::component::diff::DiffMode;
use gpui_kit::component::input::Rope;
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::*;

use crate::app::set_native_menus;
use crate::config::{WindowBoundsState, WorkspaceConfig};
use crate::i18n::Locale;
use crate::theme::{
    shortcut_label, MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, PIPELINE_TARGET_ID, SIDEBAR_WIDTH,
};
use crate::views::editor_pane::DiffStats;
use crate::views::preview::VisualPreview;
use crate::workspace::io::{register_event_driven_hotkey, AttachedBinaryFile, HotkeyStatus};
use crate::workspace::options::default_options_map;
use crate::workspace::pipeline::build_pipeline_tool_choices;
use crate::workspace::samples::sample_input_for_target;
use crate::workspace::FerKitWorkspace;

pub(crate) struct TabSession {
    pub(crate) tab_id: u64,
    pub(crate) target_id: &'static str,
    pub(crate) left_rope: Rope,
    pub(crate) right_rope: Rope,
    pub(crate) output_rope: Rope,
    pub(crate) pending_binary_file: Option<AttachedBinaryFile>,
    pub(crate) option_values: HashMap<&'static str, ToolOptions>,
    pub(crate) visual_preview: Option<VisualPreview>,
    pub(crate) last_error: Option<String>,
    pub(crate) last_diff_stats: Option<DiffStats>,
    pub(crate) last_duration_ms: Option<f64>,
}

impl FerKitWorkspace {
    /// Builds a sanitized `WorkspaceConfig` snapshot from current workspace state (secrets stripped).
    pub(crate) fn build_config_snapshot(&self) -> WorkspaceConfig {
        let tool_options = WorkspaceConfig::capture_non_secret_tool_options(
            &self.registry,
            &self.saved_tool_options,
        );
        let mut cfg = WorkspaceConfig {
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
            window_bounds: self.window_bounds,
            sidebar_width: ((self.sidebar_width - SIDEBAR_WIDTH).abs() > 0.5)
                .then_some(self.sidebar_width),
            sidebar_collapsed: self.sidebar_collapsed,
            split_ratio: ((self.split_ratio - 0.5).abs() > 0.005).then_some(self.split_ratio),
            tool_options,
            auto_detect_clipboard: self.auto_detect_clipboard,
            global_hotkey_enabled: self.global_hotkey_enabled,
            global_hotkey: self.global_hotkey.clone(),
        };
        cfg.sanitize_pipeline_secrets(&self.registry);
        cfg
    }

    pub(crate) fn persist_config(&self) {
        if !self.options.persist_config {
            return;
        }
        self.build_config_snapshot().save();
    }

    /// Updates workspace-level saved non-secret options for `tool_id` without disturbing other tabs.
    pub(crate) fn record_saved_tool_options(&mut self, tool_id: &'static str, opts: &ToolOptions) {
        let Some(tool) = self.registry.get(tool_id) else {
            return;
        };
        let schema = tool.options_schema();
        let safe = opts.without_secrets(&schema);
        let entry = self
            .saved_tool_options
            .entry(tool.id())
            .or_insert_with(|| ToolOptions::from_defaults(&schema));
        for (k, v) in safe.iter() {
            entry.insert(k, v.clone());
        }
    }

    pub fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.locale_menu_open = false;
        self.palette_open = false;
        self.settings_open = true;
        cx.notify();
    }

    pub fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            self.settings_open = false;
            self.focus_handle.focus(window, cx);
            cx.notify();
        }
    }

    pub fn set_auto_detect_clipboard(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.auto_detect_clipboard = enabled;
        if !enabled {
            self.clipboard_banner_visible = false;
        }
        self.persist_config();
        cx.notify();
    }

    pub fn set_global_hotkey_enabled(
        &mut self,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.global_hotkey_enabled = enabled;
        self.reconfigure_global_hotkey(window, cx);
        self.persist_config();
        cx.notify();
    }

    pub fn set_global_hotkey_preset(
        &mut self,
        preset: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.global_hotkey = preset;
        self.reconfigure_global_hotkey(window, cx);
        self.persist_config();
        cx.notify();
    }

    pub(crate) fn reconfigure_global_hotkey(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self._hotkey_task = None;
        if self._hotkey_manager.is_some() {
            GlobalHotKeyEvent::set_event_handler::<fn(GlobalHotKeyEvent)>(None);
            self._hotkey_manager = None;
        }
        if !self.options.enable_global_hotkey || !self.global_hotkey_enabled {
            self.hotkey_status = HotkeyStatus::Disabled;
            return;
        }
        let combo = self.active_hotkey_combo().to_owned();
        let (manager, signal, status) = register_event_driven_hotkey(&combo);
        self._hotkey_manager = manager;
        self.hotkey_status = status;
        self._hotkey_task = signal.map(|signal| {
            cx.spawn_in(window, async move |this, cx| loop {
                signal.wait().await;
                let ok = this
                    .update_in(cx, |workspace, window, cx| {
                        cx.activate(true);
                        window.activate_window();
                        if workspace.auto_detect_clipboard {
                            workspace.refresh_clipboard(false, window, cx);
                        }
                    })
                    .is_ok();
                if !ok {
                    break;
                }
            })
        });
    }

    pub fn clear_recent_tools(&mut self, cx: &mut Context<Self>) {
        if !self.recent_tools.is_empty() {
            self.recent_tools.clear();
            self.persist_config();
            cx.notify();
        }
    }

    pub fn reset_saved_tool_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let defaults = default_options_map(&self.registry);
        self.saved_tool_options = defaults.clone();
        self.option_values = defaults.clone();
        for tab in &mut self.tabs {
            tab.option_values = defaults.clone();
        }
        self.rebuild_option_inputs(window, cx);
        self.sync_editor_highlighters(cx);
        self.persist_config();
        if self.auto_run {
            self.trigger_execute_immediate(window, cx);
        } else {
            cx.notify();
        }
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
        self.persist_config();
        cx.notify();
    }

    pub fn set_sidebar_width(&mut self, width: f32, cx: &mut Context<Self>) {
        if !width.is_finite() {
            return;
        }
        let clamped = width.clamp(180.0, 420.0);
        if (clamped - self.sidebar_width).abs() >= 1.0 {
            self.sidebar_width = clamped;
            self.persist_config();
            cx.notify();
        }
    }

    pub fn set_split_ratio(&mut self, ratio: f32) {
        if !ratio.is_finite() {
            return;
        }
        let clamped = ratio.clamp(0.2, 0.8);
        if (clamped - self.split_ratio).abs() >= 0.005 {
            self.split_ratio = clamped;
            self.persist_config();
        }
    }

    pub(crate) fn record_window_bounds(&mut self, window: &Window) {
        let wb = window.window_bounds();
        let maximized = matches!(wb, WindowBounds::Maximized(_));
        let b = wb.get_bounds();
        let next = WindowBoundsState {
            x: f32::from(b.origin.x).round(),
            y: f32::from(b.origin.y).round(),
            width: f32::from(b.size.width).round(),
            height: f32::from(b.size.height).round(),
            maximized,
        };
        if !next.is_valid(MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT) {
            return;
        }
        let changed = self.window_bounds.is_none_or(|prev| {
            (prev.x - next.x).abs() >= 2.0
                || (prev.y - next.y).abs() >= 2.0
                || (prev.width - next.width).abs() >= 2.0
                || (prev.height - next.height).abs() >= 2.0
                || prev.maximized != next.maximized
        });
        if changed {
            self.window_bounds = Some(next);
            self.persist_config();
        }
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
            tab.visual_preview = self.visual_preview.clone();
            tab.last_error = self.last_error.clone();
            tab.last_diff_stats = self.last_diff_stats;
            tab.last_duration_ms = self.last_duration_ms;
        }
    }

    pub fn open_new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.snapshot_current_tab(cx);
        let tab_id = self.next_tab_id;
        self.next_tab_id += 1;
        let sample = sample_input_for_target(&self.registry, "json-format");
        let sl = sample.as_ref().map(|s| s.left.as_ref()).unwrap_or("");
        let sr = sample.as_ref().map(|s| s.right.as_ref()).unwrap_or("");
        self.tabs.push(TabSession {
            tab_id,
            target_id: "json-format",
            left_rope: Rope::from_str(sl),
            right_rope: Rope::from_str(sr),
            output_rope: Rope::new(),
            pending_binary_file: None,
            option_values: default_options_map(&self.registry),
            visual_preview: None,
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
        self.visual_preview = self.tabs[idx].visual_preview.clone();
        self.last_error = self.tabs[idx].last_error.clone();
        self.last_diff_stats = self.tabs[idx].last_diff_stats;
        self.last_duration_ms = self.tabs[idx].last_duration_ms;
        self.copied_feedback = false;
        self.saved_feedback = false;

        let left_str = self.tabs[idx].left_rope.to_string();
        let right_str = self.tabs[idx].right_rope.to_string();
        let output_str = self.tabs[idx].output_rope.to_string();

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
        if let Some(bin) = self.pending_binary_file.clone() {
            let updated_placeholder =
                crate::workspace::io::format_binary_placeholder(locale, &bin.path, bin.bytes_len);
            self.suppress_editor_autorun = true;
            self.primary_input.update(cx, |state, cx| {
                state.set_value(updated_placeholder, window, cx);
            });
            self.suppress_editor_autorun = false;
        }
        // Clear any cached palette highlight indices from the previous locale so char indices
        // never mis-index newly localized tool names.
        self.palette_highlights.clear();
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

            let prev_sample = sample_input_for_target(&self.registry, prev_tool_id);
            let prev_sample_left = prev_sample.as_ref().map(|s| s.left.as_ref()).unwrap_or("");
            let prev_sample_right = prev_sample.as_ref().map(|s| s.right.as_ref()).unwrap_or("");
            let next_sample = sample_input_for_target(&self.registry, target_id);
            let sample_left = next_sample.as_ref().map(|s| s.left.as_ref()).unwrap_or("");
            let sample_right = next_sample.as_ref().map(|s| s.right.as_ref()).unwrap_or("");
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
                    || is_builtin_right_sample(&self.registry, rope)
            };

            self.suppress_editor_autorun = true;
            if replace_left {
                self.primary_input.update(cx, |state, cx| {
                    state.set_value(sample_left, window, cx);
                });
                if let Some(sample) = &next_sample {
                    if !sample.options.is_empty() {
                        if let Some(tool) = self.registry.get(target_id) {
                            let defaults = ToolOptions::from_defaults(&tool.options_schema());
                            let opts = self
                                .option_values
                                .entry(target_id)
                                .or_insert_with(|| defaults.clone());
                            let mut patched = false;
                            for (k, v) in &sample.options {
                                if opts.get(k) == defaults.get(k) {
                                    opts.insert(*k, v.clone());
                                    patched = true;
                                }
                            }
                            if patched {
                                self.rebuild_option_inputs(window, cx);
                            }
                        }
                    }
                }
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

fn is_builtin_right_sample(registry: &ToolRegistry, rope: &Rope) -> bool {
    registry.list().iter().filter(|t| t.is_two_pane()).any(|t| {
        t.sample_input()
            .is_some_and(|s| !s.right.is_empty() && rope_equals_str(rope, &s.right))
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
