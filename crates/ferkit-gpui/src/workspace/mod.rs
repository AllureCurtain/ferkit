//! Main GPUI + GPUI Kit workspace shell wired to `ferkit-core`.
//!
//! Modular layout:
//! - [`samples`]: curated default inputs for all tools + pipeline composer
//! - [`options`]: per-tab option values, dynamic `Input` / `NumberInput` / `Select` builders, syntax routing
//! - [`tabs`]: multi-tab session isolation, favorites, theme & config persistence
//! - [`execution`]: debounced background execution, cancellation, diff parsing, regex highlights
//! - [`pipeline`]: CyberChef-style visual recipe composer with full tool picker & CLI export
//! - [`io`]: file open/save, drag-and-drop binary/text loading, Swap & Flip, clipboard & global hotkeys

mod actions;
mod data_grid;
mod execution;
pub(crate) mod io;
mod json_tree;
pub(crate) mod options;
pub(crate) mod pipeline;
mod preferences;
mod render;
pub(crate) mod samples;
mod tabs;

#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ferkit_core::{
    CancellationToken, DetectionMatch, OptionKind, OptionValue, StepTrace, Tool, ToolOptions,
    ToolRegistry,
};

use gpui_kit::component::diff::{DiffMode, DiffState};
use gpui_kit::component::input::{
    EditorState, InputContent, InputEvent, InputState, RangeDecorationCollection,
};
use gpui_kit::component::select::{SearchableVec, SelectEvent, SelectState};
use gpui_kit::*;

use crate::config::{
    default_global_hotkey, ExecutionHistoryEntry, SavedPipelineRecipe, WindowBoundsState,
    WorkspaceConfig, WorkspaceOptions,
};
use crate::i18n::Locale;
use crate::theme::{resolve_syntax_languages, PIPELINE_TARGET_ID, SIDEBAR_WIDTH};
use crate::views::editor_pane::DiffStats;
use crate::views::preview::VisualPreview;
use crate::views::sidebar::Sidebar;

use self::io::{register_event_driven_hotkey, AttachedBinaryFile, HotkeyStatus};
use self::options::{default_options_map, OptionSelectChoice};
use self::pipeline::{build_pipeline_tool_choices, PipelineToolOption};
use self::tabs::{TabEditors, TabSession};

/// GPUI Kit updates the current syntax tree on set_value, then discards it.
/// Drop it first for whole-document replacements to avoid reparsing the old buffer.
pub(crate) fn replace_editor_text(
    editor: &Entity<EditorState>,
    text: impl Into<InputContent>,
    window: &mut Window,
    cx: &mut App,
) {
    editor.update(cx, |state, cx| {
        if state.text().len() > 0 {
            state.set_highlighter(state.language_name(), cx);
        }
        state.set_value(text, window, cx);
    });
}

pub struct FerKitWorkspace {
    sidebar: Entity<Sidebar>,
    pub(crate) registry: ToolRegistry,
    pub(crate) options: WorkspaceOptions,
    pub(crate) active_tool_id: &'static str,
    pub(crate) dark_mode: bool,
    pub(crate) locale: Locale,
    pub(crate) locale_menu_open: bool,
    pub(crate) settings_open: bool,
    pub(crate) restore_inputs: bool,
    pub(crate) help_open: bool,
    pub(crate) check_updates: bool,
    pub(crate) update_state: preferences::UpdateState,
    pub(crate) hotkey_input: Entity<InputState>,
    pub(crate) started_at: std::time::Instant,
    pub(crate) step_progress: Arc<std::sync::atomic::AtomicUsize>,
    pub(crate) _progress_task: Option<Task<()>>,
    pub(crate) dirty: bool,
    pub(crate) edit_revision: u64,
    pub(crate) close_pending: bool,
    pub(crate) _clipboard_task: Option<Task<()>>,
    pub(crate) favorite_tools: Vec<&'static str>,
    pub(crate) recent_tools: Vec<&'static str>,
    pub(crate) execution_history: Vec<ExecutionHistoryEntry>,
    pub(crate) soft_wrap: bool,
    pub(crate) editor_font_size: u16,
    pub(crate) window_bounds: Option<WindowBoundsState>,
    pub(crate) sidebar_width: f32,
    pub(crate) sidebar_collapsed: bool,
    pub(crate) split_ratio: f32,
    pub(crate) auto_detect_clipboard: bool,
    pub(crate) global_hotkey_enabled: bool,
    pub(crate) global_hotkey: Option<String>,
    pub(crate) hotkey_status: HotkeyStatus,
    _window_bounds_sub: Subscription,
    pub(crate) visual_preview: Option<VisualPreview>,
    pub(crate) preview_mode_visual: bool,
    pub(crate) preview_collapsed_dirs: HashSet<String>,
    pub(crate) preview_pdf_page: usize,
    pub(crate) preview_md_chunk: usize,
    pub(crate) image_compare_split: f32,
    pub(crate) image_compare_side_by_side: bool,
    pub(crate) image_preview_zoom: u16,
    pub(crate) copied_palette_swatch: Option<String>,
    pub(crate) crop_drag_start: Option<Point<Pixels>>,
    pub(crate) preview_breaking_only: bool,
    pub(crate) preview_hex_diff_index: usize,
    pub(crate) clipboard_match: Option<DetectionMatch>,
    pub(crate) clipboard_banner_visible: bool,
    pub(crate) dropped_file_suggestion: Option<(std::path::PathBuf, DetectionMatch)>,
    pub(crate) _hotkey_manager: Option<io::RegisteredHotkey>,
    pub(crate) _hotkey_task: Option<Task<()>>,

    // Multi-tab workspace state
    pub(crate) tabs: Vec<TabSession>,
    pub(crate) active_tab_id: u64,
    pub(crate) next_tab_id: u64,
    pub(crate) tab_lru_seq: u64,

    // Visual Recipe Pipeline state (steps, full tool picker, saved recipes, per-step args, intermediate preview)
    pub(crate) pipeline_steps: Vec<String>,
    pub(crate) pipeline_step_args: Vec<String>,
    pub(crate) saved_recipes: Vec<SavedPipelineRecipe>,
    pub(crate) project_recipes: Vec<ferkit_core::ProjectRecipe>,
    pub(crate) pipeline_recipe_name_input: Entity<InputState>,
    pub(crate) pipeline_arg_inputs: Vec<Entity<InputState>>,
    pub(crate) _pipeline_arg_subs: Vec<Subscription>,
    pub(crate) pipeline_tool_picker: Entity<SelectState<SearchableVec<PipelineToolOption>>>,
    _pipeline_picker_sub: Subscription,
    pub(crate) pipeline_traces: Vec<StepTrace>,
    json_tree: Option<Arc<json_tree::JsonTree>>,
    data_grid: Option<Arc<data_grid::DataGrid>>,
    pub(crate) change_ranges: Vec<execution::ChangeRange>,
    pub(crate) encoded_output: Option<std::sync::Arc<Vec<u8>>>,
    pub(crate) pipeline_final_output: String,
    pub(crate) pipeline_selected_step: Option<usize>,
    pub(crate) pipeline_cli_copied: bool,
    pub(crate) editing_step: Option<usize>,
    pub(crate) step_options: ToolOptions,

    // Focus roots for workspace-scoped actions & live key-capture panel
    focus_handle: FocusHandle,
    pub(crate) key_capture_focus: FocusHandle,
    pub(crate) options_expanded: bool,

    // Per-tab option state, workspace-level persisted overrides, & dynamic schema-driven widgets
    pub(crate) option_values: HashMap<&'static str, ToolOptions>,
    pub(crate) saved_tool_options: HashMap<&'static str, ToolOptions>,
    pub(crate) text_option_inputs: HashMap<String, Entity<InputState>>,
    pub(crate) int_option_inputs: HashMap<String, Entity<InputState>>,
    pub(crate) select_option_states:
        HashMap<String, Entity<SelectState<SearchableVec<OptionSelectChoice>>>>,
    pub(crate) _option_subs: Vec<Subscription>,

    // Dual-pane large-text editor states + Native DiffState + Regex decorations
    pub(crate) primary_input: Entity<EditorState>,
    pub(crate) secondary_input: Entity<EditorState>,
    pub(crate) output_editor: Entity<EditorState>,
    pub(crate) diff_state: Entity<DiffState>,
    pub(crate) diff_mode: DiffMode,
    pub(crate) regex_decorations: RangeDecorationCollection,
    pub(crate) regex_match_count: Option<usize>,
    pub(crate) suppress_editor_autorun: bool,
    _editor_subs: Vec<Subscription>,
    _recipe_name_sub: Subscription,

    // Execution & File I/O state
    pub(crate) pending_binary_file: Option<AttachedBinaryFile>,
    pub(crate) pending_multi_files: Vec<AttachedBinaryFile>,
    pub(crate) right_file: Option<AttachedBinaryFile>,
    pub(crate) auto_run: bool,
    pub(crate) is_running: bool,
    pub(crate) last_duration_ms: Option<f64>,
    pub(crate) last_error: Option<String>,
    pub(crate) last_diff_stats: Option<DiffStats>,
    pub(crate) copied_feedback: bool,
    pub(crate) saved_feedback: bool,
    pub(crate) cancel_token: CancellationToken,
    pub(crate) exec_generation: u64,
    pub(crate) _exec_task: Option<Task<()>>,
    pub(crate) _io_task: Option<Task<()>>,

    // Cmd+K command palette state + scroll synchronization
    pub(crate) palette_open: bool,
    palette_input: Entity<InputState>,
    palette_scroll: UniformListScrollHandle,
    palette_selected: usize,
    palette_results: Vec<Arc<dyn Tool>>,
    palette_highlights: Vec<(Vec<u32>, Vec<u32>)>,
    _palette_sub: Subscription,
}

impl Drop for FerKitWorkspace {
    fn drop(&mut self) {
        self.cancel_token.cancel();
        if self.options.persist_config {
            WorkspaceConfig::flush_pending_saves();
        }
    }
}

impl FerKitWorkspace {
    #[cfg(test)]
    pub fn new_for_test(cfg: WorkspaceConfig, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new_with_options(cfg, WorkspaceOptions::isolated(), window, cx)
    }

    pub fn new_with_options(
        cfg: WorkspaceConfig,
        options: WorkspaceOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut cfg = cfg;
        let registry = ToolRegistry::with_builtin_tools();
        cfg.sanitize_tool_options(&registry);
        let total_tools = registry.list().len();
        let locale = cfg
            .locale
            .as_deref()
            .and_then(Locale::from_code)
            .unwrap_or_else(Locale::detect_system);
        gpui_kit::component::set_locale(locale.code());

        let auto_detect_clipboard = cfg.auto_detect_clipboard;
        let global_hotkey_enabled = cfg.global_hotkey_enabled;
        let global_hotkey = cfg.global_hotkey.clone();
        let resolved_hotkey = cfg.resolved_global_hotkey().to_owned();

        let resolve_target = |raw: &str| -> &'static str {
            if raw == PIPELINE_TARGET_ID {
                PIPELINE_TARGET_ID
            } else {
                registry.get(raw).map(|t| t.id()).unwrap_or("json-format")
            }
        };

        let mut favorite_tools = Vec::new();
        for raw_fav in &cfg.favorite_tools {
            if let Some(tool) = registry.get(raw_fav) {
                if !favorite_tools.contains(&tool.id()) {
                    favorite_tools.push(tool.id());
                }
            }
        }

        let mut recent_tools = Vec::new();
        for raw_recent in &cfg.recent_tools {
            if let Some(tool) = registry.get(raw_recent) {
                if !recent_tools.contains(&tool.id()) {
                    recent_tools.push(tool.id());
                    if recent_tools.len() >= 8 {
                        break;
                    }
                }
            }
        }

        let soft_wrap = cfg.soft_wrap;
        let editor_font_size = cfg.editor_font_size.clamp(10, 24);
        let sidebar_width = cfg
            .sidebar_width
            .filter(|w| w.is_finite())
            .map(|w| w.clamp(180.0, 420.0))
            .unwrap_or(SIDEBAR_WIDTH);
        let sidebar_collapsed = cfg.sidebar_collapsed;
        let split_ratio = cfg
            .split_ratio
            .filter(|r| r.is_finite())
            .map(|r| r.clamp(0.2, 0.8))
            .unwrap_or(0.5);
        let saved_tool_options_raw = cfg.tool_options.clone();
        let window_bounds = cfg.window_bounds;
        let saved_recipes: Vec<SavedPipelineRecipe> = cfg
            .saved_recipes
            .into_iter()
            .filter(|r| !r.name.trim().is_empty() && !r.steps.is_empty())
            .collect();
        let execution_history = cfg.execution_history;
        let project_recipes = if options.persist_config {
            std::env::current_dir()
                .map(|cwd| ferkit_core::discover_project_recipes(&cwd, &registry))
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let apply_saved_tool_options = |opt_map: &mut HashMap<&'static str, ToolOptions>| {
            for (tool_id, saved_opts) in &saved_tool_options_raw {
                if let Some(tool) = registry.get(tool_id) {
                    let schema = tool.options_schema();
                    let safe = saved_opts.without_secrets(&schema);
                    if let Some(entry) = opt_map.get_mut(tool.id()) {
                        for (k, v) in safe.iter() {
                            entry.insert(k, v.clone());
                        }
                    }
                }
            }
        };

        let mut saved_tool_options = default_options_map(&registry);
        apply_saved_tool_options(&mut saved_tool_options);

        if cfg.open_tabs.is_empty() {
            cfg.open_tabs.push("json-format".to_owned());
        }
        let mut tabs = Vec::new();
        let default_recipe = SavedPipelineRecipe {
            name: String::new(),
            steps: cfg.pipeline_steps,
            step_args: cfg.pipeline_step_args,
        };
        for (idx, raw_tab) in cfg.open_tabs.iter().enumerate() {
            let target_id = resolve_target(raw_tab);
            let saved = cfg
                .tab_sessions
                .get_mut(idx)
                .map(std::mem::take)
                .unwrap_or_default();
            let mut opt_map = default_options_map(&registry);
            apply_saved_tool_options(&mut opt_map);
            if let (Some(overrides), Some(opts)) = (saved.options, opt_map.get_mut(target_id)) {
                for (k, v) in overrides.iter() {
                    opts.insert(k, v.clone());
                }
            }
            let mut tab = TabSession::new(idx as u64 + 1, target_id, opt_map, &registry);
            if let Some(draft) = saved.draft {
                tab.draft = draft;
                tab.dirty = true;
            }
            let recipe = saved.pipeline.unwrap_or_else(|| default_recipe.clone());
            tab.recipe = recipe.known_steps(&registry);
            tabs.push(tab);
        }
        let next_tab_id = tabs.len() as u64 + 1;
        let desired_target = resolve_target(&cfg.active_target);
        let active_tab_idx = cfg
            .active_index
            .filter(|&i| tabs.get(i).is_some_and(|t| t.target_id == desired_target))
            .or_else(|| tabs.iter().position(|t| t.target_id == desired_target))
            .unwrap_or(0);
        tabs[active_tab_idx].last_used_seq = 1;
        let current = &tabs[active_tab_idx];
        let pipeline_steps = current.recipe.steps.clone();
        let pipeline_step_args = current.recipe.step_args.clone();
        let dirty = current.dirty;
        let active_tab_id = tabs[active_tab_idx].tab_id;
        let active_tool_id = tabs[active_tab_idx].target_id;
        let option_values = tabs[active_tab_idx].option_values.clone();

        let focus_handle = cx.focus_handle();
        let key_capture_focus = cx.focus_handle();
        let (in_lang, out_lang) =
            resolve_syntax_languages(&registry, active_tool_id, option_values.get(active_tool_id));
        let editors = TabEditors::new(
            &current.draft,
            in_lang,
            out_lang,
            soft_wrap,
            locale,
            window,
            cx,
        );
        let TabEditors {
            primary_input,
            secondary_input,
            output_editor,
            diff_state,
            regex_decorations,
            subscriptions,
        } = editors;
        let pipeline_recipe_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(locale.recipe_name_placeholder()));
        let recipe_name_sub = cx.subscribe_in(
            &pipeline_recipe_name_input,
            window,
            |this, _, ev, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.pipeline_save_current_recipe(window, cx);
                }
            },
        );

        let pipeline_tool_picker = cx.new(|cx| {
            SelectState::new(
                build_pipeline_tool_choices(&registry, locale),
                None,
                window,
                cx,
            )
            .searchable(true)
        });
        let pipeline_picker_sub = cx.subscribe_in(
            &pipeline_tool_picker,
            window,
            |this, picker, ev, window, cx| {
                if let SelectEvent::Confirm(Some(tool_id)) = ev {
                    let chosen_id = *tool_id;
                    this.pipeline_add_step(chosen_id, window, cx);
                    picker.update(cx, |state, cx| {
                        state.set_selected_index(None, window, cx);
                    });
                }
            },
        );

        let palette_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(locale.palette_placeholder(total_tools))
        });
        let palette_sub = cx.subscribe(&palette_input, |this, input, ev, cx| {
            if matches!(ev, InputEvent::Change) {
                let query = input.read(cx).value().to_string();
                let hits = this.search_tools_multilingual_with_highlights(&query);
                this.palette_results = hits.iter().map(|h| Arc::clone(&h.tool)).collect();
                this.palette_highlights = hits
                    .into_iter()
                    .map(|h| (h.name_indices, h.id_indices))
                    .collect();
                this.palette_selected = 0;
                this.palette_scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            }
        });

        let palette_results = registry.list().to_vec();
        let (hotkey_manager, hotkey_signal, hotkey_status) =
            if options.enable_global_hotkey && global_hotkey_enabled {
                register_event_driven_hotkey(&resolved_hotkey)
            } else {
                (None, None, HotkeyStatus::Disabled)
            };
        let hotkey_task = hotkey_signal.map(|signal| {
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

        let window_bounds_sub = cx.observe_window_bounds(window, |this, window, _cx| {
            this.record_window_bounds(window);
        });

        let workspace_handle = cx.entity();
        let mut workspace = Self {
            sidebar: cx.new(|cx| Sidebar::new(workspace_handle, cx)),
            registry,
            options,
            active_tool_id,
            dark_mode: cfg.dark_mode,
            locale,
            locale_menu_open: false,
            settings_open: false,
            restore_inputs: cfg.restore_inputs,
            help_open: options.persist_config && !cfg.welcome_seen,
            check_updates: cfg.check_updates,
            update_state: preferences::UpdateState::Idle,
            started_at: std::time::Instant::now(),
            step_progress: Arc::default(),
            _progress_task: None,
            hotkey_input: cx.new(|cx| {
                let mut input = InputState::new(window, cx).placeholder("Ctrl+Alt+K");
                input.set_value(resolved_hotkey, window, cx);
                input
            }),
            dirty,
            edit_revision: 0,
            close_pending: false,
            _clipboard_task: None,
            editing_step: None,
            step_options: ToolOptions::new(),
            right_file: None,
            favorite_tools,
            recent_tools,
            execution_history,
            soft_wrap,
            editor_font_size,
            window_bounds,
            sidebar_width,
            sidebar_collapsed,
            split_ratio,
            auto_detect_clipboard,
            global_hotkey_enabled,
            global_hotkey,
            hotkey_status,
            _window_bounds_sub: window_bounds_sub,
            visual_preview: None,
            preview_mode_visual: true,
            preview_collapsed_dirs: HashSet::new(),
            preview_pdf_page: 0,
            preview_md_chunk: 0,
            image_compare_split: 0.5,
            image_compare_side_by_side: false,
            image_preview_zoom: 0,
            copied_palette_swatch: None,
            crop_drag_start: None,
            preview_breaking_only: false,
            preview_hex_diff_index: 0,
            clipboard_match: None,
            clipboard_banner_visible: false,
            dropped_file_suggestion: None,
            _hotkey_manager: hotkey_manager,
            _hotkey_task: hotkey_task,
            tabs,
            active_tab_id,
            next_tab_id,
            tab_lru_seq: 1,
            pipeline_steps,
            pipeline_step_args,
            saved_recipes,
            project_recipes,
            pipeline_recipe_name_input,
            pipeline_arg_inputs: Vec::new(),
            _pipeline_arg_subs: Vec::new(),
            pipeline_tool_picker,
            _pipeline_picker_sub: pipeline_picker_sub,
            pipeline_traces: Vec::new(),
            json_tree: None,
            data_grid: None,
            change_ranges: vec![],
            encoded_output: None,
            pipeline_final_output: String::new(),
            pipeline_selected_step: None,
            pipeline_cli_copied: false,
            focus_handle,
            key_capture_focus,
            options_expanded: false,
            option_values,
            saved_tool_options,
            text_option_inputs: HashMap::new(),
            int_option_inputs: HashMap::new(),
            select_option_states: HashMap::new(),
            _option_subs: Vec::new(),
            primary_input,
            secondary_input,
            output_editor,
            diff_state,
            diff_mode: DiffMode::Split,
            regex_decorations,
            regex_match_count: None,
            suppress_editor_autorun: false,
            _editor_subs: subscriptions,
            _recipe_name_sub: recipe_name_sub,
            pending_binary_file: None,
            pending_multi_files: Vec::new(),
            auto_run: cfg.auto_run,
            is_running: false,
            last_duration_ms: None,
            last_error: None,
            last_diff_stats: None,
            copied_feedback: false,
            saved_feedback: false,
            cancel_token: CancellationToken::new(),
            exec_generation: 0,
            _exec_task: None,
            _io_task: None,
            palette_open: false,
            palette_input,
            palette_scroll: UniformListScrollHandle::new(),
            palette_selected: 0,
            palette_results,
            palette_highlights: Vec::new(),
            _palette_sub: palette_sub,
        };

        if options.enable_clipboard && auto_detect_clipboard {
            workspace.refresh_clipboard(false, window, cx);
        }
        if options.persist_config {
            let weak = cx.weak_entity();
            window.on_window_should_close(cx, move |window, cx| {
                weak.update(cx, |ws, cx| ws.request_close(None, window, cx))
                    .unwrap_or(true)
            });
        }
        if workspace.check_updates && options.persist_config {
            workspace.check_release(cx);
        }
        workspace.rebuild_option_inputs(window, cx);
        workspace.rebuild_pipeline_arg_inputs(window, cx);
        workspace.sync_editor_highlighters(cx);
        workspace.focus_handle.focus(window, cx);
        if workspace.auto_run {
            workspace.trigger_execute_immediate(window, cx);
        }
        workspace
    }

    pub fn active_hotkey_combo(&self) -> &str {
        self.global_hotkey
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(default_global_hotkey())
    }

    pub(crate) fn reset_interactive_preview_state(&mut self) {
        self.preview_collapsed_dirs.clear();
        self.preview_pdf_page = 0;
        self.preview_md_chunk = 0;
        self.image_compare_split = 0.5;
        self.image_compare_side_by_side = false;
        self.image_preview_zoom = 0;
        self.copied_palette_swatch = None;
        self.crop_drag_start = None;
        self.preview_breaking_only = false;
        self.preview_hex_diff_index = 0;
    }

    pub(crate) fn select_primary_range(
        &mut self,
        range: std::ops::Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.primary_input.update(cx, |editor, cx| {
            let len = editor.text().len();
            if range.start <= range.end && range.end <= len {
                editor.set_selected_range(range, cx);
                editor.focus(window, cx);
            }
        });
    }

    pub(crate) fn select_pair_ranges(
        &mut self,
        left: Option<std::ops::Range<usize>>,
        right: Option<std::ops::Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.primary_input.update(cx, |editor, cx| {
            if let Some(range) = left {
                let len = editor.text().len();
                if range.start <= range.end && range.end <= len {
                    editor.set_selected_range(range, cx);
                }
            }
            editor.focus(window, cx);
        });
        if let Some(range) = right {
            self.secondary_input.update(cx, |editor, cx| {
                let len = editor.text().len();
                if range.start <= range.end && range.end <= len {
                    editor.set_selected_range(range, cx);
                }
            });
        }
    }

    pub(crate) fn apply_primary_input_text(
        &mut self,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pending_binary_file = None;
        self.pending_multi_files.clear();
        self.dropped_file_suggestion = None;
        self.suppress_editor_autorun = true;
        replace_editor_text(&self.primary_input, text, window, cx);
        self.suppress_editor_autorun = false;
        self.inputs_changed(true, false, window, cx);
        if !self.auto_run {
            self.trigger_execute_immediate(window, cx);
        }
    }

    pub(crate) fn toggle_breaking_only_filter(&mut self, cx: &mut Context<Self>) {
        self.preview_breaking_only = !self.preview_breaking_only;
        cx.notify();
    }

    pub(crate) fn set_active_hex_diff_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.preview_hex_diff_index != index {
            self.preview_hex_diff_index = index;
            cx.notify();
        }
    }

    pub(crate) fn apply_active_str_option(
        &mut self,
        key: &'static str,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active_id = self.active_tool_id;
        let defaults = self
            .registry
            .get(active_id)
            .map(|t| options::default_options_for_tool(t.as_ref()))
            .unwrap_or_default();
        let opts = self
            .option_values
            .entry(active_id)
            .or_insert_with(|| defaults);
        opts.insert(key, OptionValue::Text(value));
        let snapshot = opts.clone();
        self.record_saved_tool_options(active_id, &snapshot);
        self.rebuild_option_inputs(window, cx);
        self.sync_editor_highlighters(cx);
        self.persist_config();
        self.trigger_execute_immediate(window, cx);
    }

    pub(crate) fn apply_active_int_option(
        &mut self,
        key: &'static str,
        value: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active_id = self.active_tool_id;
        let defaults = self
            .registry
            .get(active_id)
            .map(|t| options::default_options_for_tool(t.as_ref()))
            .unwrap_or_default();
        let opts = self
            .option_values
            .entry(active_id)
            .or_insert_with(|| defaults);
        opts.insert(key, OptionValue::Int(value));
        let snapshot = opts.clone();
        self.record_saved_tool_options(active_id, &snapshot);
        self.rebuild_option_inputs(window, cx);
        self.sync_editor_highlighters(cx);
        self.persist_config();
        self.trigger_execute_immediate(window, cx);
    }

    pub(crate) fn set_crop_drag_start(&mut self, pos: Option<Point<Pixels>>) {
        self.crop_drag_start = pos;
    }

    pub(crate) fn take_crop_drag_start(&mut self) -> Option<Point<Pixels>> {
        self.crop_drag_start.take()
    }

    pub(crate) fn toggle_preview_dir(&mut self, path: String, cx: &mut Context<Self>) {
        if !self.preview_collapsed_dirs.remove(&path) {
            self.preview_collapsed_dirs.insert(path);
        }
        cx.notify();
    }

    pub(crate) fn toggle_archive_extract_path(
        &mut self,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active_id = self.active_tool_id;
        let current = self
            .option_values
            .get(active_id)
            .map(|o| o.get_str("extract", ""))
            .unwrap_or("");
        let mut paths: Vec<String> = serde_json::from_str(current).unwrap_or_default();
        if let Some(pos) = paths.iter().position(|p| p == &path) {
            paths.remove(pos);
        } else {
            paths.push(path);
        }
        let next_value = if paths.is_empty() {
            "[]".to_owned()
        } else {
            serde_json::to_string(&paths).unwrap_or_else(|_| "[]".to_owned())
        };
        if let Some(input) = self.text_option_inputs.get("extract").cloned() {
            if input.read(cx).value().as_ref() != next_value.as_str() {
                input.update(cx, |state, cx| {
                    state.set_value(next_value.clone(), window, cx);
                });
            }
        }
        let opts = self.option_values.entry(active_id).or_default();
        opts.insert("extract", OptionValue::Text(next_value));
        let snapshot = opts.clone();
        self.record_saved_tool_options(active_id, &snapshot);
        self.persist_config();
        self.trigger_execute_immediate(window, cx);
    }

    pub(crate) fn set_active_pdf_page(&mut self, page: usize, cx: &mut Context<Self>) {
        if self.preview_pdf_page != page {
            self.preview_pdf_page = page;
            cx.notify();
        }
    }

    pub(crate) fn set_active_md_chunk(&mut self, chunk: usize, cx: &mut Context<Self>) {
        if self.preview_md_chunk != chunk {
            self.preview_md_chunk = chunk;
            cx.notify();
        }
    }

    pub(crate) fn copy_palette_swatch(&mut self, hex: String, cx: &mut Context<Self>) {
        self.copied_palette_swatch = Some(hex.clone());
        cx.notify();
        if !self.options.enable_clipboard {
            return;
        }
        cx.background_executor()
            .spawn(async move {
                match arboard::Clipboard::new() {
                    Ok(mut cb) => {
                        if let Err(err) = cb.set_text(hex) {
                            tracing::warn!(?err, "failed to copy palette swatch to clipboard");
                        }
                    }
                    Err(err) => {
                        tracing::warn!(?err, "failed to open system clipboard for palette swatch");
                    }
                }
            })
            .detach();
    }

    pub(crate) fn set_image_compare_split(&mut self, ratio: f32, cx: &mut Context<Self>) {
        if !ratio.is_finite() {
            return;
        }
        let clamped = ratio.clamp(0.0, 1.0);
        if (self.image_compare_split - clamped).abs() >= 0.001 {
            self.image_compare_split = clamped;
            cx.notify();
        }
    }

    pub(crate) fn toggle_image_compare_side_by_side(&mut self, cx: &mut Context<Self>) {
        self.image_compare_side_by_side = !self.image_compare_side_by_side;
        cx.notify();
    }

    pub(crate) fn set_image_preview_zoom(&mut self, zoom: u16, cx: &mut Context<Self>) {
        if self.image_preview_zoom != zoom {
            self.image_preview_zoom = zoom;
            cx.notify();
        }
    }

    pub(crate) fn apply_interactive_crop_rect(
        &mut self,
        x: i64,
        y: i64,
        width: i64,
        height: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active_id = self.active_tool_id;
        let schema = self
            .registry
            .get(active_id)
            .map(|t| t.options_schema())
            .unwrap_or_default();
        let clamp_for = |key: &str, raw: i64| -> i64 {
            schema
                .iter()
                .find(|s| s.key == key)
                .map(|s| match s.kind {
                    OptionKind::Int { min, max } => {
                        let mut v = raw;
                        if let Some(lo) = min {
                            v = v.max(lo);
                        }
                        if let Some(hi) = max {
                            v = v.min(hi);
                        }
                        v
                    }
                    _ => raw,
                })
                .unwrap_or(raw)
        };
        let coords = [
            ("x", clamp_for("x", x)),
            ("y", clamp_for("y", y)),
            ("width", clamp_for("width", width)),
            ("height", clamp_for("height", height)),
        ];
        for (key, value) in coords {
            if let Some(int_input) = self.int_option_inputs.get(key).cloned() {
                let target_text = value.to_string();
                if int_input.read(cx).value().as_ref() != target_text.as_str() {
                    int_input.update(cx, |state, cx| {
                        state.set_value(target_text, window, cx);
                    });
                }
            }
        }
        let opts = self.option_values.entry(active_id).or_default();
        for (key, value) in coords {
            opts.insert(key, OptionValue::Int(value));
        }
        let snapshot = opts.clone();
        self.record_saved_tool_options(active_id, &snapshot);
        self.persist_config();
        self.trigger_execute_immediate(window, cx);
    }
}
