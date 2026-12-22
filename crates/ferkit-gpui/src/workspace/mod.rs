//! Main GPUI + GPUI Kit workspace shell wired to `ferkit-core`.
//!
//! Modular layout:
//! - [`samples`]: curated default inputs for all 112 tools + pipeline composer
//! - [`options`]: per-tab option values, dynamic `Input` / `NumberInput` / `Select` builders, syntax routing
//! - [`tabs`]: multi-tab session isolation, favorites, theme & config persistence
//! - [`execution`]: debounced background execution, cancellation, diff parsing, regex highlights
//! - [`pipeline`]: CyberChef-style visual recipe composer with arbitrary 112-tool picker & CLI export
//! - [`io`]: file open/save, drag-and-drop binary/text loading, Swap & Flip, clipboard & global hotkeys

mod actions;
mod execution;
pub(crate) mod io;
pub(crate) mod options;
pub(crate) mod pipeline;
mod render;
pub(crate) mod samples;
mod tabs;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;

use ferkit_core::{
    CancellationToken, DetectionMatch, SmartDetector, StepTrace, Tool, ToolOptions, ToolRegistry,
};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager};
use gpui_kit::component::diff::{DiffMode, DiffState};
use gpui_kit::component::input::{
    EditorState, InputEvent, InputState, RangeDecorationCollection, Rope,
};
use gpui_kit::component::select::{SearchableVec, SelectEvent, SelectState};
use gpui_kit::*;

use crate::config::{
    default_global_hotkey, SavedPipelineRecipe, WindowBoundsState, WorkspaceConfig,
    WorkspaceOptions,
};
use crate::i18n::Locale;
use crate::theme::{resolve_syntax_languages, shortcut_label, PIPELINE_TARGET_ID, SIDEBAR_WIDTH};
use crate::views::editor_pane::DiffStats;
use crate::views::preview::VisualPreview;

use self::io::{register_event_driven_hotkey, AttachedBinaryFile, HotkeyStatus};
use self::options::{default_options_map, OptionSelectChoice};
use self::pipeline::{build_pipeline_tool_choices, PipelineToolOption};
use self::samples::sample_input_for_target;
use self::tabs::TabSession;

pub struct FerKitWorkspace {
    pub(crate) registry: ToolRegistry,
    pub(crate) options: WorkspaceOptions,
    pub(crate) active_tool_id: &'static str,
    pub(crate) dark_mode: bool,
    pub(crate) locale: Locale,
    pub(crate) locale_menu_open: bool,
    pub(crate) settings_open: bool,
    pub(crate) favorite_tools: Vec<&'static str>,
    pub(crate) recent_tools: Vec<&'static str>,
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
    pub(crate) clipboard_match: Option<DetectionMatch>,
    pub(crate) clipboard_banner_visible: bool,
    pub(crate) _hotkey_manager: Option<GlobalHotKeyManager>,
    pub(crate) _hotkey_task: Option<Task<()>>,

    // Multi-tab workspace state
    pub(crate) tabs: Vec<TabSession>,
    pub(crate) active_tab_id: u64,
    pub(crate) next_tab_id: u64,

    // Visual Recipe Pipeline state (steps, arbitrary 112-tool picker, saved recipes, per-step args, intermediate preview)
    pub(crate) pipeline_steps: Vec<String>,
    pub(crate) pipeline_step_args: Vec<String>,
    pub(crate) saved_recipes: Vec<SavedPipelineRecipe>,
    pub(crate) pipeline_recipe_name_input: Entity<InputState>,
    pub(crate) pipeline_arg_inputs: Vec<Entity<InputState>>,
    pub(crate) _pipeline_arg_subs: Vec<Subscription>,
    pub(crate) pipeline_tool_picker: Entity<SelectState<SearchableVec<PipelineToolOption>>>,
    _pipeline_picker_sub: Subscription,
    pub(crate) pipeline_traces: Vec<StepTrace>,
    pub(crate) pipeline_final_output: String,
    pub(crate) pipeline_selected_step: Option<usize>,
    pub(crate) pipeline_cli_copied: bool,

    // Focus root for workspace-scoped actions
    focus_handle: FocusHandle,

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

    // Execution & File I/O state
    pub(crate) pending_binary_file: Option<AttachedBinaryFile>,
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
    palette_scroll: ScrollHandle,
    palette_selected: usize,
    palette_results: Vec<Arc<dyn Tool>>,
    palette_highlights: Vec<(Vec<u32>, Vec<u32>)>,
    _palette_sub: Subscription,
}

impl Drop for FerKitWorkspace {
    fn drop(&mut self) {
        if self._hotkey_manager.is_some() {
            GlobalHotKeyEvent::set_event_handler::<fn(GlobalHotKeyEvent)>(None);
        }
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

        let clipboard_match = if options.enable_clipboard && auto_detect_clipboard {
            match arboard::Clipboard::new() {
                Ok(mut cb) => match cb.get_text() {
                    Ok(text) => SmartDetector::detect_best(&registry, &text),
                    Err(err) => {
                        tracing::debug!(?err, "startup clipboard text unavailable");
                        None
                    }
                },
                Err(err) => {
                    tracing::warn!(?err, "failed to initialize system clipboard on startup");
                    None
                }
            }
        } else {
            None
        };
        let clipboard_banner_visible = clipboard_match.is_some();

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

        let mut tabs = Vec::new();
        let mut next_tab_id = 1u64;
        for raw_tab in &cfg.open_tabs {
            let target_id = resolve_target(raw_tab);
            let sample = sample_input_for_target(&registry, target_id);
            let sl = sample.as_ref().map(|s| s.left.as_ref()).unwrap_or("");
            let sr = sample.as_ref().map(|s| s.right.as_ref()).unwrap_or("");
            let mut opt_map = default_options_map(&registry);
            apply_saved_tool_options(&mut opt_map);
            if let Some(s) = &sample {
                if !s.options.is_empty() {
                    if let Some(tool) = registry.get(target_id) {
                        let defaults = ToolOptions::from_defaults(&tool.options_schema());
                        if let Some(opts) = opt_map.get_mut(target_id) {
                            for (k, v) in &s.options {
                                if opts.get(k) == defaults.get(k) {
                                    opts.insert(*k, v.clone());
                                }
                            }
                        }
                    }
                }
            }
            tabs.push(TabSession {
                tab_id: next_tab_id,
                target_id,
                left_rope: Rope::from_str(sl),
                right_rope: Rope::from_str(sr),
                output_rope: Rope::new(),
                pending_binary_file: None,
                option_values: opt_map,
                visual_preview: None,
                last_error: None,
                last_diff_stats: None,
                last_duration_ms: None,
            });
            next_tab_id += 1;
        }
        if tabs.is_empty() {
            let sample = sample_input_for_target(&registry, "json-format");
            let sl = sample.as_ref().map(|s| s.left.as_ref()).unwrap_or("");
            let sr = sample.as_ref().map(|s| s.right.as_ref()).unwrap_or("");
            let mut opt_map = default_options_map(&registry);
            apply_saved_tool_options(&mut opt_map);
            tabs.push(TabSession {
                tab_id: 1,
                target_id: "json-format",
                left_rope: Rope::from_str(sl),
                right_rope: Rope::from_str(sr),
                output_rope: Rope::new(),
                pending_binary_file: None,
                option_values: opt_map,
                visual_preview: None,
                last_error: None,
                last_diff_stats: None,
                last_duration_ms: None,
            });
            next_tab_id = 2;
        }

        let desired_target = resolve_target(&cfg.active_target);
        let active_tab_idx = tabs
            .iter()
            .position(|t| t.target_id == desired_target)
            .unwrap_or(0);
        let active_tab_id = tabs[active_tab_idx].tab_id;
        let active_tool_id = tabs[active_tab_idx].target_id;
        let option_values = tabs[active_tab_idx].option_values.clone();

        let focus_handle = cx.focus_handle();
        let (in_lang, out_lang) =
            resolve_syntax_languages(&registry, active_tool_id, option_values.get(active_tool_id));
        let initial_left = tabs[active_tab_idx].left_rope.to_string();
        let initial_right = tabs[active_tab_idx].right_rope.to_string();

        let mut regex_deco_holder: Option<RangeDecorationCollection> = None;
        let open_hint = shortcut_label("O");
        let primary_input = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .language(in_lang)
                .line_number(true)
                .soft_wrap(soft_wrap)
                .placeholder(locale.input_placeholder(&open_hint));
            if !initial_left.is_empty() {
                state.set_value(initial_left, window, cx);
            }
            regex_deco_holder = Some(state.create_range_decorations_collection(Vec::new(), cx));
            state
        });
        let regex_decorations = regex_deco_holder.expect("initialized range decorations");

        let secondary_input = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .language(in_lang)
                .line_number(true)
                .soft_wrap(soft_wrap)
                .placeholder(locale.right_placeholder());
            if !initial_right.is_empty() {
                state.set_value(initial_right, window, cx);
            }
            state
        });

        let output_editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(out_lang)
                .line_number(true)
                .soft_wrap(soft_wrap)
                .placeholder(locale.output_placeholder())
        });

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

        let diff_state = cx.new(|cx| DiffState::new(Vec::new(), cx).with_mode(DiffMode::Split));

        let primary_sub = cx.subscribe_in(&primary_input, window, |this, _, ev, window, cx| {
            if matches!(ev, InputEvent::Change) && !this.suppress_editor_autorun {
                if this.pending_binary_file.is_some() {
                    this.pending_binary_file = None;
                }
                if this.auto_run {
                    this.schedule_debounced_execute(window, cx);
                }
            }
        });
        let secondary_sub = cx.subscribe_in(&secondary_input, window, |this, _, ev, window, cx| {
            if matches!(ev, InputEvent::Change) && this.auto_run && !this.suppress_editor_autorun {
                this.schedule_debounced_execute(window, cx);
            }
        });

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
                this.palette_scroll.scroll_to_item(0);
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

        let mut pipeline_steps = Vec::new();
        let mut pipeline_step_args = Vec::new();
        for (idx, id) in cfg.pipeline_steps.into_iter().enumerate() {
            if registry.get(&id).is_some() {
                pipeline_steps.push(id);
                pipeline_step_args
                    .push(cfg.pipeline_step_args.get(idx).cloned().unwrap_or_default());
            }
        }
        if pipeline_steps.is_empty() {
            pipeline_steps = vec!["base64-decode".to_owned(), "json-format".to_owned()];
            pipeline_step_args = vec![String::new(), "sort_keys=true".to_owned()];
        }

        let window_bounds_sub = cx.observe_window_bounds(window, |this, window, _cx| {
            this.record_window_bounds(window);
        });

        let mut workspace = Self {
            registry,
            options,
            active_tool_id,
            dark_mode: cfg.dark_mode,
            locale,
            locale_menu_open: false,
            settings_open: false,
            favorite_tools,
            recent_tools,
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
            clipboard_match,
            clipboard_banner_visible,
            _hotkey_manager: hotkey_manager,
            _hotkey_task: hotkey_task,
            tabs,
            active_tab_id,
            next_tab_id,
            pipeline_steps,
            pipeline_step_args,
            saved_recipes,
            pipeline_recipe_name_input,
            pipeline_arg_inputs: Vec::new(),
            _pipeline_arg_subs: Vec::new(),
            pipeline_tool_picker,
            _pipeline_picker_sub: pipeline_picker_sub,
            pipeline_traces: Vec::new(),
            pipeline_final_output: String::new(),
            pipeline_selected_step: None,
            pipeline_cli_copied: false,
            focus_handle,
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
            _editor_subs: vec![primary_sub, secondary_sub, recipe_name_sub],
            pending_binary_file: None,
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
            palette_scroll: ScrollHandle::new(),
            palette_selected: 0,
            palette_results,
            palette_highlights: Vec::new(),
            _palette_sub: palette_sub,
        };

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
}
