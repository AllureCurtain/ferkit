//! Multi-tab workspace session management, tool selection, favorites, and theme persistence.

use std::collections::HashMap;

use ferkit_core::{ToolOptions, ToolRegistry};
use gpui_kit::component::diff::{DiffMode, DiffState};
use gpui_kit::component::input::{EditorState, InputEvent, RangeDecorationCollection, Rope};
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::*;

use crate::app::set_native_menus;
use crate::config::{
    Draft, DraftText, SavedPipelineRecipe, SavedTab, WindowBoundsState, WorkspaceConfig,
};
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
use crate::workspace::{replace_editor_text, FerKitWorkspace};

/// Maximum number of inactive tabs allowed to retain heavy result caches simultaneously.
pub(crate) const MAX_CACHED_INACTIVE_TABS: usize = 3;

/// Heavy derived result caches owned by a tab (evicted in LRU order for older inactive tabs).
#[derive(Default)]
pub(crate) struct TabResultCache {
    pub(super) json_tree: Option<std::sync::Arc<super::json_tree::JsonTree>>,
    pub(super) data_grid: Option<std::sync::Arc<super::data_grid::DataGrid>>,
    pub(crate) visual_preview: Option<VisualPreview>,
    pub(crate) encoded_output: Option<std::sync::Arc<Vec<u8>>>,
}

impl TabResultCache {
    pub(crate) fn clear(&mut self) {
        self.json_tree = None;
        self.data_grid = None;
        self.visual_preview = None;
        self.encoded_output = None;
    }

    pub(crate) fn has_heavy_cache(&self) -> bool {
        self.json_tree.is_some()
            || self.data_grid.is_some()
            || self.visual_preview.is_some()
            || self.encoded_output.is_some()
    }
}

pub(crate) struct TabSession {
    pub(crate) tab_id: u64,
    pub(crate) target_id: &'static str,
    pub(super) editors: Option<TabEditors>,
    pub(super) draft: Draft,
    pub(super) dirty: bool,
    pub(super) recipe: SavedPipelineRecipe,
    pub(crate) cache: TabResultCache,
    pub(crate) last_used_seq: u64,
    pub(crate) cache_evicted: bool,
    traces: Vec<ferkit_core::StepTrace>,
    final_output: String,
    selected: Option<usize>,
    right_file: Option<AttachedBinaryFile>,
    change_ranges: Vec<super::execution::ChangeRange>,
    matches: Option<usize>,
    pub(crate) pending_binary_file: Option<AttachedBinaryFile>,
    pub(crate) pending_multi_files: Vec<AttachedBinaryFile>,
    pub(crate) option_values: HashMap<&'static str, ToolOptions>,
    pub(crate) last_error: Option<String>,
    pub(crate) last_diff_stats: Option<DiffStats>,
    pub(crate) last_duration_ms: Option<f64>,
}

impl TabSession {
    pub(super) fn new(
        tab_id: u64,
        target_id: &'static str,
        mut option_values: HashMap<&'static str, ToolOptions>,
        registry: &ToolRegistry,
    ) -> Self {
        let mut draft = Draft::default();
        if let Some(sample) = sample_input_for_target(registry, target_id) {
            draft.left = DraftText(Rope::from_str(&sample.left));
            draft.right = DraftText(Rope::from_str(&sample.right));
            if let (Some(tool), Some(opts)) =
                (registry.get(target_id), option_values.get_mut(target_id))
            {
                let defaults = ToolOptions::from_defaults(&tool.options_schema());
                for (k, v) in sample.options {
                    if opts.get(k) == defaults.get(k) {
                        opts.insert(k, v);
                    }
                }
            }
        }
        let defaults = WorkspaceConfig::default();
        Self {
            tab_id,
            target_id,
            editors: None,
            draft,
            dirty: false,
            recipe: SavedPipelineRecipe {
                name: String::new(),
                steps: defaults.pipeline_steps,
                step_args: defaults.pipeline_step_args,
            },
            cache: TabResultCache::default(),
            last_used_seq: 0,
            cache_evicted: false,
            traces: Vec::new(),
            final_output: String::new(),
            selected: None,
            right_file: None,
            change_ranges: vec![],
            matches: None,
            pending_binary_file: None,
            pending_multi_files: Vec::new(),
            option_values,
            last_error: None,
            last_diff_stats: None,
            last_duration_ms: None,
        }
    }

    /// Parks all active-tab fields from `ws` into this session atomically.
    fn park_from(&mut self, ws: &mut FerKitWorkspace, recipe: SavedPipelineRecipe, seq: u64) {
        self.editors = Some(TabEditors {
            primary_input: ws.primary_input.clone(),
            secondary_input: ws.secondary_input.clone(),
            output_editor: ws.output_editor.clone(),
            diff_state: ws.diff_state.clone(),
            regex_decorations: ws.regex_decorations.clone(),
            subscriptions: std::mem::take(&mut ws._editor_subs),
        });
        self.target_id = ws.active_tool_id;
        self.dirty = ws.dirty;
        self.recipe = recipe;
        self.last_used_seq = seq;
        self.cache_evicted = false;
        self.cache = TabResultCache {
            json_tree: ws.json_tree.take(),
            data_grid: ws.data_grid.take(),
            visual_preview: ws.visual_preview.take(),
            encoded_output: ws.encoded_output.take(),
        };
        self.traces = std::mem::take(&mut ws.pipeline_traces);
        self.final_output = std::mem::take(&mut ws.pipeline_final_output);
        self.selected = ws.pipeline_selected_step;
        self.change_ranges = std::mem::take(&mut ws.change_ranges);
        self.matches = ws.regex_match_count;
        self.pending_binary_file = ws.pending_binary_file.take();
        self.pending_multi_files = std::mem::take(&mut ws.pending_multi_files);
        self.right_file = ws.right_file.take();
        self.option_values = std::mem::take(&mut ws.option_values);
        self.last_error = ws.last_error.take();
        self.last_diff_stats = ws.last_diff_stats;
        self.last_duration_ms = ws.last_duration_ms;
    }

    /// Restores all parked fields from this session into `ws`. Returns `true` if heavy caches
    /// were previously evicted while inactive and need a lightweight re-run when `auto_run` is on.
    fn restore_into(
        &mut self,
        ws: &mut FerKitWorkspace,
        seq: u64,
        window: &mut Window,
        cx: &mut Context<FerKitWorkspace>,
    ) -> bool {
        let was_evicted = std::mem::take(&mut self.cache_evicted);
        self.last_used_seq = seq;
        ws.active_tab_id = self.tab_id;
        ws.active_tool_id = self.target_id;
        ws.dirty = self.dirty;
        ws.pipeline_recipe_name_input.update(cx, |state, cx| {
            state.set_value(self.recipe.name.clone(), window, cx);
        });
        ws.pending_binary_file = self.pending_binary_file.take();
        ws.pending_multi_files = std::mem::take(&mut self.pending_multi_files);
        ws.dropped_file_suggestion = None;
        ws.right_file = self.right_file.take();
        ws.option_values = std::mem::take(&mut self.option_values);
        ws.json_tree = self.cache.json_tree.take();
        ws.data_grid = self.cache.data_grid.take();
        ws.visual_preview = self.cache.visual_preview.take();
        ws.encoded_output = self.cache.encoded_output.take();
        ws.last_error = self.last_error.take();
        ws.last_diff_stats = self.last_diff_stats;
        ws.last_duration_ms = self.last_duration_ms;
        ws.change_ranges = std::mem::take(&mut self.change_ranges);
        ws.regex_match_count = self.matches;
        ws.pipeline_steps = self.recipe.steps.clone();
        ws.pipeline_step_args = self.recipe.step_args.clone();
        ws.pipeline_traces = std::mem::take(&mut self.traces);
        ws.pipeline_final_output = std::mem::take(&mut self.final_output);
        ws.pipeline_selected_step = self.selected;
        ws.editing_step = None;
        ws.options_expanded = false;
        ws.pipeline_cli_copied = false;
        ws.copied_feedback = false;
        ws.saved_feedback = false;
        ws.reset_interactive_preview_state();
        let editors = self.editors.take().unwrap_or_else(|| {
            let (input, output) = crate::theme::resolve_syntax_languages(
                &ws.registry,
                self.target_id,
                ws.option_values.get(self.target_id),
            );
            TabEditors::new(
                &self.draft,
                input,
                output,
                ws.soft_wrap,
                ws.locale,
                window,
                cx,
            )
        });
        ws.primary_input = editors.primary_input;
        ws.secondary_input = editors.secondary_input;
        ws.output_editor = editors.output_editor;
        ws.diff_state = editors.diff_state;
        ws.regex_decorations = editors.regex_decorations;
        ws._editor_subs = editors.subscriptions;
        was_evicted
    }
}

/// Park inactive editors intact, including undo, cursor, scrolling, decorations and the native diff.
pub(super) struct TabEditors {
    pub(super) primary_input: Entity<EditorState>,
    pub(super) secondary_input: Entity<EditorState>,
    pub(super) output_editor: Entity<EditorState>,
    pub(super) diff_state: Entity<DiffState>,
    pub(super) regex_decorations: RangeDecorationCollection,
    pub(super) subscriptions: Vec<Subscription>,
}

impl TabEditors {
    pub(super) fn new(
        draft: &Draft,
        input_lang: &'static str,
        output_lang: &'static str,
        wrap: bool,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<FerKitWorkspace>,
    ) -> Self {
        let mut editor = |lang, placeholder: String, text: &Rope, cursor: usize| {
            cx.new(|cx| {
                let mut state = EditorState::new(window, cx)
                    .language(lang)
                    .line_number(true)
                    .soft_wrap(wrap)
                    .placeholder(placeholder);
                if text.len() > 0 {
                    let value = text.to_string();
                    let cursor = if value.is_char_boundary(cursor) {
                        cursor
                    } else {
                        0
                    };
                    state.set_value(value, window, cx);
                    state.set_selected_range(cursor..cursor, cx);
                }
                state
            })
        };
        let primary_input = editor(
            input_lang,
            locale.input_placeholder(&shortcut_label("O")),
            &draft.left.0,
            draft.left_cursor,
        );
        let secondary_input = editor(
            input_lang,
            locale.right_placeholder().to_owned(),
            &draft.right.0,
            draft.right_cursor,
        );
        let output_editor = editor(
            output_lang,
            locale.output_placeholder().to_owned(),
            &Rope::new(),
            0,
        );
        let regex_decorations = primary_input.update(cx, |state, cx| {
            state.create_range_decorations_collection(Vec::new(), cx)
        });
        let diff_state = cx.new(|cx| DiffState::new(Vec::new(), cx).with_mode(DiffMode::Split));
        let mut subscriptions = Vec::new();
        for input in [&primary_input, &secondary_input] {
            subscriptions.push(
                cx.subscribe_in(input, window, |ws, editor, ev, window, cx| {
                    if ws.suppress_editor_autorun || !matches!(ev, InputEvent::Change) {
                        return;
                    }
                    if *editor == ws.primary_input {
                        ws.pending_binary_file = None;
                        ws.pending_multi_files.clear();
                        ws.dropped_file_suggestion = None;
                    } else if *editor == ws.secondary_input {
                        ws.right_file = None;
                    } else {
                        return;
                    }
                    ws.inputs_changed(true, true, window, cx);
                }),
            );
        }
        Self {
            primary_input,
            secondary_input,
            output_editor,
            regex_decorations,
            diff_state,
            subscriptions,
        }
    }
}

impl FerKitWorkspace {
    pub(super) fn remember_input(&mut self, cx: &App) {
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|t| t.tab_id == self.active_tab_id)
        {
            let left = self.primary_input.read(cx);
            let right = self.secondary_input.read(cx);
            tab.draft = Draft {
                left: DraftText(left.text().clone()),
                right: DraftText(right.text().clone()),
                left_cursor: left.cursor(),
                right_cursor: right.cursor(),
            };
            tab.dirty = self.dirty;
        }
    }

    pub fn set_restore_inputs(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.restore_inputs = enabled;
        self.remember_input(cx);
        self.persist_config();
        cx.notify();
    }

    pub(super) fn inputs_changed(
        &mut self,
        edited: bool,
        debounce: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_revision = self.edit_revision.wrapping_add(1);
        self.dirty = edited;
        self.remember_input(cx);
        if self.restore_inputs {
            self.persist_config();
        }
        if !self.auto_run {
            self.invalidate_output(window, cx);
        } else if debounce {
            self.schedule_debounced_execute(window, cx);
        } else {
            self.trigger_execute_immediate(window, cx);
        }
    }

    pub(super) fn current_recipe(&self) -> SavedPipelineRecipe {
        SavedPipelineRecipe {
            name: String::new(),
            steps: self.pipeline_steps.clone(),
            step_args: self.pipeline_step_args.clone(),
        }
    }

    /// Builds a sanitized `WorkspaceConfig` snapshot from current workspace state (secrets stripped).
    pub(crate) fn build_config_snapshot(&self) -> WorkspaceConfig {
        let tool_options = WorkspaceConfig::capture_non_secret_tool_options(
            &self.registry,
            &self.saved_tool_options,
        );
        let mut cfg = WorkspaceConfig {
            active_index: self
                .tabs
                .iter()
                .position(|t| t.tab_id == self.active_tab_id),
            restore_inputs: self.restore_inputs,
            welcome_seen: true,
            check_updates: self.check_updates,
            tab_sessions: self
                .tabs
                .iter()
                .map(|tab| {
                    let active = tab.tab_id == self.active_tab_id;
                    let (left, multi, right, opts) = if active {
                        (
                            &self.pending_binary_file,
                            &self.pending_multi_files,
                            &self.right_file,
                            &self.option_values,
                        )
                    } else {
                        (
                            &tab.pending_binary_file,
                            &tab.pending_multi_files,
                            &tab.right_file,
                            &tab.option_values,
                        )
                    };
                    let draft = if self.restore_inputs && tab.dirty {
                        let mut draft = tab.draft.clone();
                        if left.is_some() || !multi.is_empty() {
                            draft.left = DraftText::default();
                        }
                        if right.is_some() {
                            draft.right = DraftText::default();
                        }
                        Some(draft)
                    } else {
                        None
                    };
                    SavedTab {
                        draft,
                        pipeline: Some(if active {
                            self.current_recipe()
                        } else {
                            tab.recipe.clone()
                        }),
                        options: opts.get(tab.target_id).cloned(),
                    }
                })
                .collect(),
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
            execution_history: self.execution_history.clone(),
        };
        cfg.sanitize_pipeline_secrets(&self.registry);
        cfg.sanitize_execution_history(&self.registry);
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
        self.help_open = false;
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
            self._clipboard_task = None;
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
        let combo = self.active_hotkey_combo().to_owned();
        self.hotkey_input
            .update(cx, |state, cx| state.set_value(combo, window, cx));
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
        self._hotkey_manager = None;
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

    /// Evicts heavy result caches from older inactive tabs beyond [`MAX_CACHED_INACTIVE_TABS`].
    pub(crate) fn evict_inactive_tab_caches(&mut self) {
        let mut candidates: Vec<(usize, u64)> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab.tab_id != self.active_tab_id && tab.cache.has_heavy_cache())
            .map(|(idx, tab)| (idx, tab.last_used_seq))
            .collect();
        if candidates.len() <= MAX_CACHED_INACTIVE_TABS {
            return;
        }
        candidates.sort_by_key(|a| std::cmp::Reverse(a.1));
        for (idx, _) in candidates.into_iter().skip(MAX_CACHED_INACTIVE_TABS) {
            self.tabs[idx].cache.clear();
            self.tabs[idx].cache_evicted = true;
        }
    }

    fn park_current_tab(&mut self, cx: &App) {
        self.remember_input(cx);
        let mut recipe = self.current_recipe();
        recipe.name = self.pipeline_recipe_name_input.read(cx).value().to_string();
        let Some(idx) = self
            .tabs
            .iter()
            .position(|t| t.tab_id == self.active_tab_id)
        else {
            return;
        };
        self.tab_lru_seq = self.tab_lru_seq.wrapping_add(1);
        let seq = self.tab_lru_seq;
        let mut tabs = std::mem::take(&mut self.tabs);
        tabs[idx].park_from(self, recipe, seq);
        self.tabs = tabs;
        self.evict_inactive_tab_caches();
    }

    pub fn open_new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(TabSession::new(
            id,
            "json-format",
            default_options_map(&self.registry),
            &self.registry,
        ));
        self.activate_tab(id, window, cx);
    }

    pub fn activate_tab(&mut self, tab_id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab_id == tab_id {
            return;
        }
        let Some(idx) = self.tabs.iter().position(|t| t.tab_id == tab_id) else {
            return;
        };
        self.cancel_execution(cx);
        self.edit_revision = self.edit_revision.wrapping_add(1);
        self.park_current_tab(cx);
        self.tab_lru_seq = self.tab_lru_seq.wrapping_add(1);
        let seq = self.tab_lru_seq;
        let mut tabs = std::mem::take(&mut self.tabs);
        let was_evicted = tabs[idx].restore_into(self, seq, window, cx);
        self.tabs = tabs;
        self.evict_inactive_tab_caches();
        self.diff_state
            .update(cx, |state, cx| state.set_mode(self.diff_mode, cx));
        for editor in [
            &self.primary_input,
            &self.secondary_input,
            &self.output_editor,
        ] {
            editor.update(cx, |state, cx| {
                state.set_soft_wrap(self.soft_wrap, window, cx);
            });
        }
        self.rebuild_option_inputs(window, cx);
        self.rebuild_pipeline_arg_inputs(window, cx);
        self.sync_editor_highlighters(cx);
        self.focus_handle.focus(window, cx);
        self.persist_config();
        if self.auto_run && (self.last_duration_ms.is_none() || was_evicted) {
            self.trigger_execute_immediate(window, cx);
        } else {
            cx.notify();
        }
    }

    pub(crate) fn request_close(
        &mut self,
        tab_id: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.remember_input(cx);
        if tab_id.is_none() {
            self.persist_config();
        }
        let persisted = tab_id.is_none()
            && self.restore_inputs
            && self.options.persist_config
            && WorkspaceConfig::config_path().is_some()
            && WorkspaceConfig::flush_pending_saves();
        let needs_confirmation = self
            .tabs
            .iter()
            .any(|tab| tab.dirty && tab_id.is_none_or(|id| tab.tab_id == id))
            && !persisted;
        if !needs_confirmation {
            return true;
        }
        if self.close_pending {
            return false;
        }
        self.close_pending = true;
        let answer = window.prompt(
            PromptLevel::Warning,
            self.locale.ui("discard_prompt"),
            None,
            &[
                self.locale.ui("cancel_action"),
                self.locale.ui("discard_action"),
            ],
            cx,
        );
        let revision = self.edit_revision;
        cx.spawn_in(window, async move |this, cx| {
            let confirmed = matches!(answer.await, Ok(1));
            let _ = this.update_in(cx, |ws, window, cx| {
                ws.close_pending = false;
                if !confirmed || ws.edit_revision != revision {
                    return;
                }
                if let Some(id) = tab_id {
                    ws.remove_tab(id, window, cx);
                } else {
                    WorkspaceConfig::flush_pending_saves();
                    cx.quit();
                }
            });
        })
        .detach();
        false
    }

    pub fn close_tab(&mut self, tab_id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() > 1 && self.request_close(Some(tab_id), window, cx) {
            self.remove_tab(tab_id, window, cx);
        }
    }

    fn remove_tab(&mut self, tab_id: u64, window: &mut Window, cx: &mut Context<Self>) {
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
        if !self.pending_multi_files.is_empty() {
            let updated_placeholder = crate::workspace::io::format_multi_file_placeholder(
                locale,
                &self.pending_multi_files,
            );
            self.suppress_editor_autorun = true;
            replace_editor_text(&self.primary_input, updated_placeholder, window, cx);
            self.suppress_editor_autorun = false;
        } else if let Some(bin) = self.pending_binary_file.clone() {
            let updated_placeholder =
                crate::workspace::io::format_binary_placeholder(locale, &bin.path, bin.bytes_len);
            self.suppress_editor_autorun = true;
            replace_editor_text(&self.primary_input, updated_placeholder, window, cx);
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
            self.edit_revision = self.edit_revision.wrapping_add(1);
            self.editing_step = None;
            self.options_expanded = false;
            self.invalidate_output(window, cx);
            self.json_tree = None;
            self.data_grid = None;
            self.change_ranges.clear();
            self.encoded_output = None;
            self.last_error = None;
            self.last_diff_stats = None;
            self.last_duration_ms = None;
            self.visual_preview = None;
            self.dropped_file_suggestion = None;
            self.pending_multi_files.clear();
            self.reset_interactive_preview_state();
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

            let replace_left =
                self.pending_binary_file.is_none() && self.pending_multi_files.is_empty() && {
                    let rope = self.primary_input.read(cx).text();
                    rope.len() == 0 || rope_equals_str(rope, prev_sample_left)
                };
            let replace_right =
                self.right_file.is_none() && target_is_two_pane && !sample_right.is_empty() && {
                    let rope = self.secondary_input.read(cx).text();
                    rope.len() == 0
                        || rope_equals_str(rope, prev_sample_right)
                        || is_builtin_right_sample(&self.registry, rope)
                };

            self.suppress_editor_autorun = true;
            if replace_left {
                replace_editor_text(&self.primary_input, sample_left, window, cx);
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
                replace_editor_text(&self.secondary_input, sample_right, window, cx);
            }

            self.suppress_editor_autorun = false;
            self.remember_input(cx);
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
