//! Main GPUI + GPUI Kit workspace shell wired to `ferkit-core`.
//!
//! Modular layout:
//! - [`samples`]: curated default inputs for all 112 tools + pipeline composer
//! - [`options`]: per-tab option values, dynamic `Input` / `NumberInput` / `Select` builders, syntax routing
//! - [`tabs`]: multi-tab session isolation, favorites, theme & config persistence
//! - [`execution`]: debounced background execution, cancellation, diff parsing, regex highlights
//! - [`pipeline`]: CyberChef-style visual recipe composer with arbitrary 112-tool picker & CLI export
//! - [`io`]: file open/save, drag-and-drop binary/text loading, Swap & Flip, clipboard & global hotkeys

mod execution;
pub(crate) mod io;
pub(crate) mod options;
pub(crate) mod pipeline;
pub(crate) mod samples;
mod tabs;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use ferkit_core::{
    CancellationToken, DetectionMatch, SmartDetector, StepTrace, Tool, ToolOptions, ToolRegistry,
};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::diff::{DiffMode, DiffState};
use gpui_kit::component::input::{
    EditorState, InputEvent, InputState, RangeDecorationCollection, Rope,
};
use gpui_kit::component::select::{SearchableVec, SelectEvent, SelectState};
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme as _, Icon, IconName, Sizable as _, TitleBar,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{
    ApplySmartDetect, ClearInput, CloseActiveTab, CloseCommandPalette, CopyOutput, MinimizeWindow,
    NewTab, NextTab, OpenInputFile, PaletteConfirm, PaletteNext, PalettePrev, PrevTab,
    RefreshClipboard, ResetEditorZoom, RunTool, SaveOutputFile, ToggleCommandPalette,
    ToggleSoftWrap, ToggleTheme, ZoomInEditor, ZoomOutEditor, ZoomWindow,
};
use crate::config::{SavedPipelineRecipe, WorkspaceConfig, WorkspaceOptions};
use crate::i18n::{tool_matches_localized_query, Locale};
use crate::theme::{
    highlighter_languages_for_tool, rope_metrics, shortcut_label, PIPELINE_TARGET_ID, SIDEBAR_WIDTH,
};
use crate::views::command_palette::render_command_palette;
use crate::views::editor_pane::{render_editor_area, DiffStats, PaneMetrics};
use crate::views::pipeline_canvas::render_pipeline_canvas;
use crate::views::preview::VisualPreview;
use crate::views::sidebar::render_sidebar;
use crate::views::status_bar::render_status_bar;
use crate::views::tab_strip::{render_tab_strip, WorkspaceTabItem};
use crate::views::toolbar::render_toolbar;
use crate::views::ToolViewLayout;

use self::io::register_event_driven_hotkey;
use self::options::{default_options_for_tool, default_options_map, OptionSelectChoice};
use self::pipeline::{build_pipeline_tool_choices, PipelineToolOption};
use self::samples::sample_input_for_tool;
use self::tabs::TabSession;

pub struct FerKitWorkspace {
    pub(crate) registry: ToolRegistry,
    pub(crate) options: WorkspaceOptions,
    pub(crate) active_tool_id: &'static str,
    pub(crate) dark_mode: bool,
    pub(crate) locale: Locale,
    pub(crate) locale_menu_open: bool,
    pub(crate) favorite_tools: Vec<&'static str>,
    pub(crate) recent_tools: Vec<&'static str>,
    pub(crate) soft_wrap: bool,
    pub(crate) editor_font_size: u16,
    pub(crate) visual_preview: Option<VisualPreview>,
    pub(crate) preview_mode_visual: bool,
    pub(crate) clipboard_match: Option<DetectionMatch>,
    pub(crate) clipboard_banner_visible: bool,
    _hotkey_manager: Option<GlobalHotKeyManager>,
    _hotkey_task: Option<Task<()>>,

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

    // Per-tab option state & dynamic schema-driven widget entities
    pub(crate) option_values: HashMap<&'static str, ToolOptions>,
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
    pub(crate) pending_binary_file: Option<PathBuf>,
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
    _palette_sub: Subscription,
}

impl Drop for FerKitWorkspace {
    fn drop(&mut self) {
        if self._hotkey_manager.is_some() {
            GlobalHotKeyEvent::set_event_handler::<fn(GlobalHotKeyEvent)>(None);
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
        let registry = ToolRegistry::with_builtin_tools();
        let total_tools = registry.list().len();
        let locale = cfg
            .locale
            .as_deref()
            .and_then(Locale::from_code)
            .unwrap_or_else(Locale::detect_system);
        gpui_kit::component::set_locale(locale.code());

        let clipboard_match = if options.enable_clipboard {
            arboard::Clipboard::new()
                .ok()
                .and_then(|mut cb| cb.get_text().ok())
                .as_deref()
                .and_then(|text| SmartDetector::detect_best(&registry, text))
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
        let saved_recipes: Vec<SavedPipelineRecipe> = cfg
            .saved_recipes
            .into_iter()
            .filter(|r| !r.name.trim().is_empty() && !r.steps.is_empty())
            .collect();

        let mut tabs = Vec::new();
        let mut next_tab_id = 1u64;
        for raw_tab in &cfg.open_tabs {
            let target_id = resolve_target(raw_tab);
            let (sl, sr) = sample_input_for_tool(target_id);
            tabs.push(TabSession {
                tab_id: next_tab_id,
                target_id,
                left_rope: Rope::from_str(sl),
                right_rope: Rope::from_str(sr),
                output_rope: Rope::new(),
                pending_binary_file: None,
                option_values: default_options_map(&registry),
                last_error: None,
                last_diff_stats: None,
                last_duration_ms: None,
            });
            next_tab_id += 1;
        }
        if tabs.is_empty() {
            let (sl, sr) = sample_input_for_tool("json-format");
            tabs.push(TabSession {
                tab_id: 1,
                target_id: "json-format",
                left_rope: Rope::from_str(sl),
                right_rope: Rope::from_str(sr),
                output_rope: Rope::new(),
                pending_binary_file: None,
                option_values: default_options_map(&registry),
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
        let (in_lang, out_lang) = highlighter_languages_for_tool(active_tool_id, None, None);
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
                this.palette_results = this.search_tools_multilingual(&query);
                this.palette_selected = 0;
                this.palette_scroll.scroll_to_item(0);
                cx.notify();
            }
        });

        let palette_results = registry.list().to_vec();
        let (hotkey_manager, hotkey_signal) = if options.enable_global_hotkey {
            register_event_driven_hotkey()
        } else {
            (None, None)
        };
        let hotkey_task = hotkey_signal.map(|signal| {
            cx.spawn_in(window, async move |this, cx| loop {
                signal.wait().await;
                let ok = this
                    .update_in(cx, |workspace, window, cx| {
                        cx.activate(true);
                        window.activate_window();
                        workspace.refresh_clipboard(false, window, cx);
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

        let mut workspace = Self {
            registry,
            options,
            active_tool_id,
            dark_mode: cfg.dark_mode,
            locale,
            locale_menu_open: false,
            favorite_tools,
            recent_tools,
            soft_wrap,
            editor_font_size,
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

    pub fn pipeline_selected_step(&self) -> Option<usize> {
        self.pipeline_selected_step
    }

    pub fn active_layout(&self) -> ToolViewLayout {
        let is_two_pane = self
            .registry
            .get(self.active_tool_id)
            .is_some_and(|t| t.is_two_pane());
        ToolViewLayout::for_tool(self.active_tool_id, is_two_pane)
    }

    pub fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette_open = true;
        self.palette_selected = 0;
        self.palette_results = self.registry.list().to_vec();
        self.palette_scroll.scroll_to_item(0);
        self.palette_input.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.focus(window, cx);
        });
        cx.notify();
    }

    pub fn close_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut changed = false;
        if self.palette_open {
            self.palette_open = false;
            self.focus_handle.focus(window, cx);
            changed = true;
        }
        if self.locale_menu_open {
            self.locale_menu_open = false;
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    /// Searches all registered tools across English IDs/names/aliases/keywords AND all
    /// localized names/summaries (Chinese, Traditional Chinese, Japanese, Korean).
    pub fn search_tools_multilingual(&self, query: &str) -> Vec<Arc<dyn Tool>> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self.registry.list().to_vec();
        }
        let mut results = self.registry.search(trimmed);
        let q_lower = trimmed.to_lowercase();
        for tool in self.registry.list() {
            if !results.iter().any(|t| t.id() == tool.id())
                && tool_matches_localized_query(tool.id(), &q_lower)
            {
                results.push(Arc::clone(tool));
            }
        }
        results
    }

    pub fn toggle_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette_open {
            self.close_command_palette(window, cx);
        } else {
            self.open_command_palette(window, cx);
        }
    }

    pub fn dismiss_clipboard_banner(&mut self, cx: &mut Context<Self>) {
        self.clipboard_banner_visible = false;
        cx.notify();
    }

    fn handle_palette_next(&mut self, _: &PaletteNext, _: &mut Window, cx: &mut Context<Self>) {
        if !self.palette_results.is_empty() {
            self.palette_selected = (self.palette_selected + 1) % self.palette_results.len();
            self.palette_scroll.scroll_to_item(self.palette_selected);
            cx.notify();
        }
    }

    fn handle_palette_prev(&mut self, _: &PalettePrev, _: &mut Window, cx: &mut Context<Self>) {
        if !self.palette_results.is_empty() {
            self.palette_selected = if self.palette_selected == 0 {
                self.palette_results.len() - 1
            } else {
                self.palette_selected - 1
            };
            self.palette_scroll.scroll_to_item(self.palette_selected);
            cx.notify();
        }
    }

    fn handle_palette_confirm(
        &mut self,
        _: &PaletteConfirm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tool) = self.palette_results.get(self.palette_selected).cloned() {
            self.select_tool(tool.id(), true, window, cx);
        }
    }
}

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
        let available_toolbar_width =
            (f32::from(window.viewport_size().width) - SIDEBAR_WIDTH).max(480.0);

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
            render_editor_area(
                layout,
                self.active_tool_id,
                locale,
                self.soft_wrap,
                self.editor_font_size,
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
                self.pending_binary_file.as_deref(),
                cx,
            )
            .into_any_element()
        };

        let theme_tip = locale.theme_tip(&shortcut_label("⇧D"));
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
            .on_action(cx.listener(|this, _: &CloseCommandPalette, window, cx| {
                this.close_command_palette(window, cx);
            }))
            .on_action(cx.listener(|this, _: &RunTool, window, cx| {
                this.trigger_execute_immediate(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleTheme, window, cx| {
                this.toggle_theme(window, cx);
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
                    .child(
                        h_flex()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_hidden()
                            .child(render_sidebar(
                                &self.registry,
                                self.active_tool_id,
                                &favorites_snapshot,
                                &recents_snapshot,
                                self.clipboard_match.as_ref(),
                                locale,
                                cx,
                            ))
                            .child(
                                v_flex()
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
                                    )),
                            ),
                    ),
            )
            .when_some(locale_menu, |root, overlay| root.child(overlay))
            .when(self.palette_open, |root| {
                root.child(render_command_palette(
                    &self.palette_input,
                    &self.palette_scroll,
                    &self.palette_results,
                    self.palette_selected,
                    locale,
                    cx,
                ))
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{FerKitWorkspace, ToolViewLayout, WorkspaceConfig, PIPELINE_TARGET_ID};
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn headless_workspace_isolated_verifies_112_tools_favorites_tabs_theme_and_pipeline(
        cx: &mut TestAppContext,
    ) {
        cx.update(gpui_kit::init);

        let (workspace, cx) = cx.add_window_view(|window, cx| {
            FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
        });
        cx.run_until_parked();

        // Verify initial state (112 tools, 4 default favorites, 3 default tabs, dark mode enabled)
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            assert_eq!(ws.registry.list().len(), 112);
            assert_eq!(ws.favorite_tools.len(), 4);
            assert_eq!(ws.active_tool_id, "json-format");
            assert!(ws.dark_mode);
            assert_eq!(ws.tabs.len(), 3);
            assert!(ws.last_error.is_none());
            assert!(ws.output_editor.read(cx).text().len() > 0);
        });

        // Toggle favorite, switch tools, toggle theme, open new tab, test arbitrary pipeline tool addition + intermediate step inspection
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.toggle_favorite_tool("binary-codec", cx);
                assert_eq!(ws.favorite_tools.len(), 5);

                ws.select_tool("x509-decode", false, window, cx);
                assert_eq!(ws.active_tool_id, "x509-decode");

                ws.select_tool("jwt-sign", false, window, cx);
                assert_eq!(ws.active_tool_id, "jwt-sign");
                // jwt-sign has 12 algorithms -> should use searchable Select dropdown
                assert!(ws.select_option_states.contains_key("algorithm"));
                // expires_in_secs is Int -> should use editable NumberInput
                assert!(ws.int_option_inputs.contains_key("expires_in_secs"));
                // secret is secret Text -> should exist in text_option_inputs
                assert!(ws.text_option_inputs.contains_key("secret"));

                ws.toggle_theme(window, cx);
                assert!(!ws.dark_mode);

                ws.open_new_tab(window, cx);
                assert_eq!(ws.tabs.len(), 4);

                ws.select_tool(PIPELINE_TARGET_ID, false, window, cx);
                // Add an arbitrary non-quick-step tool (slugify) to pipeline
                ws.pipeline_add_step("slugify", window, cx);
                ws.set_pipeline_step_arg(2, "indent=4 sort_keys=true".to_owned(), window, cx);
                assert_eq!(ws.pipeline_steps.len(), 4);
                let cli = ws.pipeline_cli_command();
                assert!(cli.contains("ferkit pipe"));
                assert!(cli.contains("indent=4"));
                assert!(cli.contains("slugify"));
            });
            let _ = window.draw(cx);
        });
        cx.run_until_parked();

        // Inspect intermediate step #1 output
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.pipeline_select_step(Some(1), window, cx);
                assert_eq!(ws.pipeline_selected_step(), Some(1));
                ws.pipeline_select_step(None, window, cx);
                assert_eq!(ws.pipeline_selected_step(), None);
            });
            let _ = window.draw(cx);
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn headless_workspace_isolates_per_tab_options_and_respects_auto_run_false(
        cx: &mut TestAppContext,
    ) {
        cx.update(gpui_kit::init);

        let (workspace, cx) = cx.add_window_view(|window, cx| {
            FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
        });
        cx.run_until_parked();

        let (tab1_id, tab2_id) = cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                let t1 = ws.active_tab_id;
                ws.set_int_option("indent", 4, window, cx);
                ws.open_new_tab(window, cx);
                let t2 = ws.active_tab_id;
                assert_ne!(t1, t2);
                // Tab 2 starts with default indent=2, independent of Tab 1's indent=4
                let t2_indent = ws
                    .option_values
                    .get("json-format")
                    .map(|o| o.get_i64("indent", -1));
                assert_eq!(t2_indent, Some(2));

                // Disable auto_run and switch back to tab 1
                ws.set_auto_run(false, window, cx);
                ws.activate_tab(t1, window, cx);
                let t1_indent = ws
                    .option_values
                    .get("json-format")
                    .map(|o| o.get_i64("indent", -1));
                assert_eq!(t1_indent, Some(4));
                assert!(
                    !ws.is_running,
                    "auto_run=false must not auto-execute on tab switch"
                );

                // Switching tools with auto_run=false must not auto-execute either
                ws.select_tool("hash", false, window, cx);
                assert!(!ws.is_running);
                assert_eq!(ws.output_editor.read(cx).text().len(), 0);

                // Manual Run must execute cleanly
                ws.trigger_execute_immediate(window, cx);
                (t1, t2)
            })
        });
        cx.run_until_parked();

        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                assert!(ws.last_error.is_none());
                assert!(ws.output_editor.read(cx).text().len() > 0);

                // Verify diff layout clear_input clears BOTH left and right buffers
                ws.select_tool("text-diff", false, window, cx);
                ws.clear_input(window, cx);
                assert_eq!(ws.primary_input.read(cx).text().len(), 0);
                assert_eq!(ws.secondary_input.read(cx).text().len(), 0);
                assert_eq!(ws.output_editor.read(cx).text().len(), 0);

                // Cleanly close tab 2
                ws.close_tab(tab2_id, window, cx);
                assert_eq!(ws.active_tab_id, tab1_id);
            });
            let _ = window.draw(cx);
        });
    }

    #[gpui_kit::test]
    fn headless_workspace_all_112_tools_run_cleanly_on_default_samples(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);

        let (workspace, cx) = cx.add_window_view(|window, cx| {
            FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
        });
        cx.run_until_parked();

        let all_ids: Vec<&'static str> = cx.update(|_, cx| {
            workspace
                .read(cx)
                .registry
                .list()
                .iter()
                .map(|t| t.id())
                .collect()
        });
        assert_eq!(all_ids.len(), 112);

        for tool_id in all_ids {
            cx.update(|window, cx| {
                workspace.update(cx, |ws, cx| {
                    ws.select_tool(tool_id, false, window, cx);
                });
            });
            cx.run_until_parked();

            cx.update(|window, cx| {
                let ws = workspace.read(cx);
                assert!(
                    ws.last_error.is_none(),
                    "tool `{tool_id}` failed on default sample: {:?}",
                    ws.last_error
                );
                assert!(
                    ws.output_editor.read(cx).text().len() > 0,
                    "tool `{tool_id}` produced empty output on default sample"
                );
                let _ = window.draw(cx);
            });
        }
    }

    #[gpui_kit::test]
    fn headless_workspace_two_pane_compare_and_swap_flip(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            // Regression test: desktop keybindings (`secondary-*` via KeyBinding::load) must never panic
            crate::app::bind_ferkit_keys(cx);
        });

        let (workspace, cx) = cx.add_window_view(|window, cx| {
            FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
        });
        cx.run_until_parked();

        // Verify startup focuses the workspace so Cmd+K / shortcuts work immediately without clicking
        cx.update(|window, cx| {
            let ws = workspace.read(cx);
            assert!(
                ws.focus_handle.is_focused(window),
                "workspace root should be focused immediately on startup"
            );
        });

        // Verify TwoPaneCompare layout on json-diff, list-compare, json-schema-validate
        for tool_id in ["json-diff", "list-compare", "json-schema-validate"] {
            cx.update(|window, cx| {
                workspace.update(cx, |ws, cx| {
                    ws.select_tool(tool_id, false, window, cx);
                    assert_eq!(ws.active_layout(), ToolViewLayout::TwoPaneCompare);
                });
            });
            cx.run_until_parked();
            cx.update(|window, cx| {
                let ws = workspace.read(cx);
                assert!(ws.last_error.is_none(), "{tool_id}: {:?}", ws.last_error);
                assert!(ws.output_editor.read(cx).text().len() > 0);
                let _ = window.draw(cx);
            });
        }

        // Verify Swap & Flip across paired tools (base64-encode -> base64-decode)
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.select_tool("base64-encode", false, window, cx);
            });
        });
        cx.run_until_parked();

        let original_input = cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                let orig = ws.primary_input.read(cx).text().to_string();
                ws.swap_io(window, cx);
                assert_eq!(ws.active_tool_id, "base64-decode");
                orig
            })
        });
        cx.run_until_parked();

        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            assert!(ws.last_error.is_none());
            assert_eq!(ws.output_editor.read(cx).text().to_string(), original_input);
        });

        // Verify Swap & Flip across single-tool directional option (base-codec encode -> decode)
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.select_tool("base-codec", false, window, cx);
            });
        });
        cx.run_until_parked();

        let base_orig = cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                let orig = ws.primary_input.read(cx).text().to_string();
                ws.swap_io(window, cx);
                let mode = ws
                    .option_values
                    .get("base-codec")
                    .map(|o| o.get_str("mode", "").to_owned());
                assert_eq!(mode.as_deref(), Some("decode"));
                orig
            })
        });
        cx.run_until_parked();

        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            assert!(ws.last_error.is_none());
            assert_eq!(ws.output_editor.read(cx).text().to_string(), base_orig);
        });

        // Verify Swap & Flip on qr-generate (default unicode render!) -> qr-decode
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.select_tool("qr-generate", false, window, cx);
            });
        });
        cx.run_until_parked();

        let qr_orig = cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                let orig = ws.primary_input.read(cx).text().to_string();
                ws.swap_io(window, cx);
                assert_eq!(ws.active_tool_id, "qr-decode");
                orig
            })
        });
        cx.run_until_parked();

        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            assert!(
                ws.last_error.is_none(),
                "qr-generate -> qr-decode Swap & Flip failed: {:?}",
                ws.last_error
            );
            assert_eq!(
                ws.output_editor.read(cx).text().to_string().trim(),
                qr_orig.trim()
            );
        });

        // Verify Swap & Flip on punycode-qp MIME header mode (`mime-header-encode-b` -> `mime-header-decode`)
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.select_tool("punycode-qp", false, window, cx);
                ws.set_text_option("mode", "mime-header-encode-b".to_owned(), window, cx);
                ws.primary_input.update(cx, |ed, cx| {
                    ed.set_value("你好 FerKit".to_owned(), window, cx);
                });
                ws.trigger_execute_immediate(window, cx);
            });
        });
        cx.run_until_parked();

        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.swap_io(window, cx);
                let mode = ws
                    .option_values
                    .get("punycode-qp")
                    .map(|o| o.get_str("mode", "").to_owned());
                assert_eq!(mode.as_deref(), Some("mime-header-decode"));
            });
        });
        cx.run_until_parked();

        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            assert!(
                ws.last_error.is_none(),
                "punycode-qp flip error: {:?}",
                ws.last_error
            );
            assert_eq!(ws.output_editor.read(cx).text().to_string(), "你好 FerKit");
        });

        // Verify binary file attachment via load_file_path + qr-decode on a real PNG file
        let tmp_png =
            std::env::temp_dir().join(format!("ferkit-gpui-qr-test-{}.png", std::process::id()));
        let png_bytes = {
            use ferkit_core::{CancellationToken, ToolInput, ToolOptions, ToolRegistry};
            let reg = ToolRegistry::with_builtin_tools();
            let qr = reg.get("qr-generate").unwrap();
            let mut opts = ToolOptions::new();
            opts.insert(
                "render",
                ferkit_core::OptionValue::Text("png-data-uri".to_owned()),
            );
            let uri = qr
                .execute(
                    &ToolInput::from_text("ferkit-binary-drop-ok"),
                    &opts,
                    &CancellationToken::new(),
                )
                .unwrap()
                .text;
            let b64 = uri.strip_prefix("data:image/png;base64,").unwrap();
            decode_b64_for_test(b64)
        };
        std::fs::write(&tmp_png, &png_bytes).unwrap();

        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.select_tool("qr-decode", false, window, cx);
                ws.load_file_path(tmp_png.clone(), window, cx);
            });
        });
        cx.run_until_parked();

        cx.update(|window, cx| {
            let ws = workspace.read(cx);
            assert!(
                ws.pending_binary_file.as_deref() == Some(tmp_png.as_path()),
                "expected binary file to be attached"
            );
            assert!(
                ws.last_error.is_none(),
                "qr-decode binary error: {:?}",
                ws.last_error
            );
            assert_eq!(
                ws.output_editor.read(cx).text().to_string().trim(),
                "ferkit-binary-drop-ok"
            );
            let _ = window.draw(cx);
        });
        let _ = std::fs::remove_file(&tmp_png);
    }

    #[gpui_kit::test]
    fn headless_workspace_multilingual_i18n_search_and_dense_toolbars(cx: &mut TestAppContext) {
        use crate::i18n::Locale;

        cx.update(gpui_kit::init);
        let (workspace, cx) = cx.add_window_view(|window, cx| {
            FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
        });
        cx.run_until_parked();

        // 1. Every one of the 112 built-in tools must have localized titles, summaries, and option labels in all 5 locales
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            assert_eq!(ws.registry.list().len(), 112);
            let mut missing_opts = Vec::new();
            for tool in ws.registry.list() {
                for locale in Locale::ALL {
                    let name = locale.tool_name(tool.id(), tool.name());
                    assert!(
                        !name.is_empty(),
                        "empty localized tool name for {} in {:?}",
                        tool.id(),
                        locale
                    );
                    let summary = locale.tool_summary(tool.id(), tool.summary());
                    assert!(
                        !summary.is_empty(),
                        "empty localized summary for {} in {:?}",
                        tool.id(),
                        locale
                    );
                    if locale != Locale::En {
                        assert_ne!(
                            summary,
                            tool.summary(),
                            "summary fell back to English for {} in {:?}",
                            tool.id(),
                            locale
                        );
                    }
                    for opt in tool.options_schema() {
                        let label = locale.option_label(opt.key, opt.label);
                        assert!(!label.is_empty());
                        if locale != Locale::En && label == opt.label {
                            missing_opts.push(format!("{:?}:{}:{}", locale, tool.id(), opt.key));
                        }
                    }
                }
            }
            assert!(
                missing_opts.is_empty(),
                "option labels fell back to English: {:?}",
                missing_opts
            );

            // 2. Multilingual search finds tools by Chinese, Japanese, Korean, and English queries
            let zh_qr = ws.search_tools_multilingual("二维码");
            assert!(
                zh_qr.iter().any(|t| t.id() == "qr-generate")
                    && zh_qr.iter().any(|t| t.id() == "qr-decode"),
                "Chinese query `二维码` must match qr-generate & qr-decode"
            );
            let zh_list = ws.search_tools_multilingual("列表");
            assert!(
                zh_list.iter().any(|t| t.id() == "list-convert"),
                "Chinese query `列表` must match list-convert"
            );
            let zh_ts = ws.search_tools_multilingual("时间戳");
            assert!(
                zh_ts.iter().any(|t| t.id() == "timestamp"),
                "Chinese query `时间戳` must match timestamp"
            );
            let ja_pw = ws.search_tools_multilingual("パスワード");
            assert!(ja_pw.iter().any(|t| t.id() == "password-gen"));
            let ko_pw = ws.search_tools_multilingual("비밀번호");
            assert!(ko_pw.iter().any(|t| t.id() == "password-gen"));
        });

        // 3. Switch across all 5 locales live and render dense multi-option toolbars without panic
        for locale in Locale::ALL {
            for tool_id in ["list-convert", "webhook-verify", "regex-test", "json-diff"] {
                cx.update(|window, cx| {
                    workspace.update(cx, |ws, cx| {
                        ws.set_locale(locale, window, cx);
                        assert_eq!(ws.locale, locale);
                        ws.select_tool(tool_id, false, window, cx);
                    });
                });
                cx.run_until_parked();
                cx.update(|window, cx| {
                    window.refresh();
                    let _ = window.draw(cx);
                    let ws = workspace.read(cx);
                    assert!(
                        ws.last_error.is_none(),
                        "{tool_id} failed in locale {locale:?}: {:?}",
                        ws.last_error
                    );
                });
            }
        }

        // 4. Regression check: Editor panes must fill full vertical container height (NOT clip at ~2-3 lines)
        for tool_id in ["list-convert", "json-diff", "text-diff", PIPELINE_TARGET_ID] {
            cx.update(|window, cx| {
                workspace.update(cx, |ws, cx| {
                    ws.select_tool(tool_id, false, window, cx);
                });
            });
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.refresh();
                let _ = window.draw(cx);
                let ws = workspace.read(cx);
                let in_bounds = ws
                    .primary_input
                    .read(cx)
                    .prepaint_caret_geometry()
                    .expect("primary editor must prepaint")
                    .input_bounds();
                let min_expected = if matches!(tool_id, "json-diff" | "text-diff") {
                    gpui_kit::px(140.0)
                } else {
                    gpui_kit::px(280.0)
                };
                assert!(
                    in_bounds.size.height >= min_expected,
                    "primary_input on `{tool_id}` collapsed to {:?} (expected >= {:?})",
                    in_bounds.size.height,
                    min_expected
                );
                if matches!(tool_id, "json-diff" | "text-diff") {
                    let sec_bounds = ws
                        .secondary_input
                        .read(cx)
                        .prepaint_caret_geometry()
                        .expect("secondary editor must prepaint")
                        .input_bounds();
                    assert!(
                        sec_bounds.size.height >= min_expected,
                        "secondary_input on `{tool_id}` collapsed to {:?} (expected >= {:?})",
                        sec_bounds.size.height,
                        min_expected
                    );
                }
                if tool_id != "text-diff" {
                    let out_bounds = ws
                        .output_editor
                        .read(cx)
                        .prepaint_caret_geometry()
                        .expect("output editor must prepaint")
                        .input_bounds();
                    assert!(
                        out_bounds.size.height >= min_expected,
                        "output_editor on `{tool_id}` collapsed to {:?} (expected >= {:?})",
                        out_bounds.size.height,
                        min_expected
                    );
                }
            });
        }
    }

    #[gpui_kit::test]
    fn headless_workspace_native_ux_preview_recipes_recents_and_localized_choices(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use gpui_kit::component::select::SelectItem as _;
        use gpui_kit::SharedString;

        use crate::app::{
            bind_ferkit_keys, set_native_menus, PaletteConfirm, PaletteNext, PalettePrev,
        };
        use crate::i18n::Locale;
        use crate::views::preview::VisualPreview;
        use crate::workspace::io::resolve_export_payload;
        use crate::workspace::options::OptionSelectChoice;

        cx.update(|cx| {
            gpui_kit::component::init(cx);
            bind_ferkit_keys(cx);
            for locale in Locale::ALL {
                set_native_menus(locale, cx);
            }
        });

        let (workspace, cx) = cx.add_window_view(|window, cx| {
            FerKitWorkspace::new_for_test(WorkspaceConfig::default(), window, cx)
        });
        cx.run_until_parked();

        // 1. Soft wrap toggle + Editor font zoom clamping (10..=24) & reset (13)
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                assert!(!ws.soft_wrap);
                assert_eq!(ws.editor_font_size, 13);
                ws.toggle_soft_wrap(window, cx);
                assert!(ws.soft_wrap);
                ws.adjust_editor_font_size(20, cx);
                assert_eq!(ws.editor_font_size, 24);
                ws.adjust_editor_font_size(-30, cx);
                assert_eq!(ws.editor_font_size, 10);
                ws.reset_editor_font_size(cx);
                assert_eq!(ws.editor_font_size, 13);
            });
            window.refresh();
            let _ = window.draw(cx);
        });

        // 2. Live visual previews: color-convert, qr-generate (png-data-uri & svg), barcode-gen, svg-placeholder
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.select_tool("color-convert", false, window, cx);
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            let _ = window.draw(cx);
            let ws = workspace.read(cx);
            assert!(
                matches!(ws.visual_preview, Some(VisualPreview::Color(_))),
                "color-convert must build a Color visual preview"
            );
            workspace.update(cx, |ws, cx| {
                ws.set_preview_mode_visual(false, cx);
                assert!(!ws.preview_mode_visual);
                ws.set_preview_mode_visual(true, cx);
                assert!(ws.preview_mode_visual);
            });
            window.refresh();
            let _ = window.draw(cx);
        });

        // QR Code PNG Data URI -> live image preview + native binary PNG export decoding
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.select_tool("qr-generate", false, window, cx);
                ws.set_select_option("render", "png-data-uri".to_owned(), window, cx);
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            let _ = window.draw(cx);
            let ws = workspace.read(cx);
            assert!(
                matches!(
                    ws.visual_preview,
                    Some(VisualPreview::Image {
                        format_label: "PNG",
                        width_px,
                        height_px,
                        is_binary_exportable: true,
                        ..
                    }) if width_px > 0 && height_px > 0
                ),
                "qr-generate png-data-uri must build exportable PNG preview with non-zero dimensions"
            );
            let out_text = ws.output_editor.read(cx).text().to_string();
            let (png_bytes, ext) = resolve_export_payload(&out_text, "txt", None);
            assert_eq!(ext, "png");
            assert!(
                png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
                "exported PNG bytes must have valid PNG magic header"
            );
            // Explicitly requesting `.txt` preserves raw Data URI text
            let (raw_bytes, _) =
                resolve_export_payload(&out_text, "txt", Some(std::path::Path::new("qr.txt")));
            assert!(raw_bytes.starts_with(b"data:image/png;base64,"));
        });

        // SVG tools: qr-generate svg, barcode-gen, svg-placeholder (svg & html-img)
        for (tool_id, opt_pair) in [
            ("qr-generate", Some(("render", "svg"))),
            ("barcode-gen", None),
            ("svg-placeholder", None),
            ("svg-placeholder", Some(("format", "html-img"))),
        ] {
            cx.update(|window, cx| {
                workspace.update(cx, |ws, cx| {
                    ws.select_tool(tool_id, false, window, cx);
                    if let Some((k, v)) = opt_pair {
                        ws.set_select_option(k, v.to_owned(), window, cx);
                    }
                });
            });
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.refresh();
                let _ = window.draw(cx);
                let ws = workspace.read(cx);
                assert!(
                    matches!(
                        ws.visual_preview,
                        Some(VisualPreview::Image {
                            format_label: "SVG",
                            width_px,
                            height_px,
                            ..
                        }) if width_px > 0 && height_px > 0
                    ),
                    "{tool_id} ({opt_pair:?}) must produce an SVG visual preview with non-zero dimensions"
                );
            });
        }

        // Markdown / HTML rich document live previews (`markdown-html` html & toc, `html-to-markdown`)
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.select_tool("markdown-html", false, window, cx);
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            let _ = window.draw(cx);
            let ws = workspace.read(cx);
            assert!(
                matches!(ws.visual_preview, Some(VisualPreview::Html(_))),
                "markdown-html (html mode) must produce a live HTML visual preview"
            );
            workspace.update(cx, |ws, cx| {
                ws.set_select_option("mode", "toc".to_owned(), window, cx);
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            let _ = window.draw(cx);
            let ws = workspace.read(cx);
            assert!(
                matches!(ws.visual_preview, Some(VisualPreview::Markdown(_))),
                "markdown-html (toc mode) must produce a live Markdown visual preview"
            );
            workspace.update(cx, |ws, cx| {
                ws.select_tool("html-to-markdown", false, window, cx);
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            let _ = window.draw(cx);
            let ws = workspace.read(cx);
            assert!(
                matches!(ws.visual_preview, Some(VisualPreview::Markdown(_))),
                "html-to-markdown must produce a live Markdown visual preview"
            );
        });

        // 3. Recently Used tools MRU tracking (skips pipeline, deduplicates, caps at 8)
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.recent_tools.clear();
                for id in [
                    "base64-encode",
                    "url-encode",
                    "hash",
                    "totp",
                    "jwt-decode",
                    "sql-format",
                    "xml-format",
                    "keygen",
                    "x509-decode",
                    "url-encode",
                    PIPELINE_TARGET_ID,
                ] {
                    ws.select_tool(id, false, window, cx);
                }
                assert_eq!(ws.recent_tools.len(), 8);
                assert_eq!(ws.recent_tools[0], "url-encode");
                assert_eq!(ws.recent_tools[1], "x509-decode");
                assert!(!ws.recent_tools.contains(&PIPELINE_TARGET_ID));
            });
        });
        cx.run_until_parked();

        // 4. Saved Pipeline Recipes CRUD (save custom, auto-name, load, delete)
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.select_tool(PIPELINE_TARGET_ID, false, window, cx);
                assert_eq!(ws.saved_recipes.len(), 3);
                ws.pipeline_clear_steps(window, cx);
                ws.pipeline_add_step("url-decode", window, cx);
                ws.pipeline_add_step("base64-decode", window, cx);
                ws.pipeline_recipe_name_input.update(cx, |input, cx| {
                    input.set_value("My Auth Decode", window, cx);
                });
                ws.pipeline_save_current_recipe(window, cx);
                assert_eq!(ws.saved_recipes.len(), 4);
                assert_eq!(ws.saved_recipes[0].name, "My Auth Decode");
                assert_eq!(
                    ws.saved_recipes[0].steps,
                    vec!["url-decode".to_owned(), "base64-decode".to_owned()]
                );
                assert!(ws.pipeline_recipe_name_input.read(cx).value().is_empty());

                // Load built-in recipe at index 2 ("Gzip → JSON")
                ws.pipeline_load_recipe(2, window, cx);
                assert_eq!(
                    ws.pipeline_steps,
                    vec!["gzip-decompress".to_owned(), "json-format".to_owned()]
                );

                // Delete custom recipe
                ws.pipeline_delete_recipe(0, cx);
                assert_eq!(ws.saved_recipes.len(), 3);
            });
            window.refresh();
            let _ = window.draw(cx);
        });
        cx.run_until_parked();

        // 5. Localized Option Choices, Descriptions & Real `ferkit-core` ToolError Localization
        for locale in [Locale::ZhCn, Locale::ZhTw, Locale::Ja, Locale::Ko] {
            for choice in ["sql-in", "rust-serde", "16", "unix", "strip-to-png"] {
                assert_ne!(
                    locale.option_choice_label(choice),
                    choice,
                    "choice `{choice}` must be localized in {locale:?}"
                );
            }
            for opt_key in ["pattern", "sort_keys", "indent", "wifi_ssid", "root_name"] {
                assert_ne!(
                    locale.option_description(opt_key, "fallback"),
                    "fallback",
                    "option description `{opt_key}` must be localized in {locale:?}"
                );
            }
        }
        let zh_choice_lbl = Locale::ZhCn.option_choice_label("sql-in");
        assert!(zh_choice_lbl.contains("SQL IN") && zh_choice_lbl.contains("字符串"));
        let choice_item = OptionSelectChoice {
            raw_value: "sql-in",
            display_label: SharedString::from(zh_choice_lbl),
        };
        assert!(choice_item.matches("sql-in"));
        assert!(choice_item.matches("字符串"));

        // Verify actual lowercase `ToolError::Display` strings from `ferkit-core` localize cleanly
        let real_json_err = ferkit_core::ToolError::InvalidInput(
            "invalid JSON: expected value at line 1".to_owned(),
        )
        .to_string();
        let loc_json_err = Locale::ZhCn.localize_error(&real_json_err);
        assert!(
            loc_json_err.contains("输入无效") && loc_json_err.contains("JSON 格式无效"),
            "got: {loc_json_err}"
        );
        assert!(loc_json_err.contains("expected value at line 1"));

        let real_pipe_err = ferkit_core::ToolError::PipelineStep {
            step: 2,
            tool: "json-format".to_owned(),
            source: Box::new(ferkit_core::ToolError::InvalidInput(
                "empty input payload".to_owned(),
            )),
        }
        .to_string();
        let loc_pipe_err = Locale::Ja.localize_error(&real_pipe_err);
        assert!(
            loc_pipe_err.contains("パイプライン手順 #2") && loc_pipe_err.contains("入力が空です"),
            "got: {loc_pipe_err}"
        );

        // Switching locale live rebuilds Select dropdown labels & binary placeholder, and tab cycling wraps
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.select_tool("list-convert", false, window, cx);
                ws.set_locale(Locale::ZhCn, window, cx);
                let preset_select = ws
                    .select_option_states
                    .get("preset")
                    .expect("list-convert preset Select state");
                let selected_val = preset_select.read(cx).selected_value().copied();
                assert_eq!(selected_val, Some("sql-in"));

                // Adjacent tab cycling (`Ctrl+Tab` / `Ctrl+Shift+Tab`) wraps cleanly across tabs
                ws.open_new_tab(window, cx);
                let count = ws.tabs.len();
                assert!(count >= 2);
                let before_id = ws.active_tab_id;
                ws.activate_adjacent_tab(1, window, cx);
                let after_next = ws.active_tab_id;
                assert_ne!(after_next, before_id);
                ws.activate_adjacent_tab(-1, window, cx);
                assert_eq!(ws.active_tab_id, before_id);
            });
            window.refresh();
            let _ = window.draw(cx);
        });

        // 6. Command Palette keyboard navigation (Next/Prev/Confirm) + Locale menu toggle + 2MB async cancel stress
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.toggle_locale_menu(cx);
                assert!(ws.locale_menu_open);
                ws.close_command_palette(window, cx);
                assert!(!ws.locale_menu_open);

                ws.open_command_palette(window, cx);
                assert!(ws.palette_open);
                assert_eq!(ws.palette_selected, 0);
                ws.handle_palette_next(&PaletteNext, window, cx);
                assert_eq!(ws.palette_selected, 1);
                ws.handle_palette_prev(&PalettePrev, window, cx);
                assert_eq!(ws.palette_selected, 0);
                let expected_first_id = ws.palette_results[0].id();
                ws.handle_palette_confirm(&PaletteConfirm, window, cx);
                assert!(!ws.palette_open);
                assert_eq!(ws.active_tool_id, expected_first_id);
            });
            window.refresh();
            let _ = window.draw(cx);
        });
        cx.run_until_parked();

        // Rapid large-payload cancellation: first 2MB payload is superseded by a clean JSON object
        let huge_payload = format!("[{}]", vec!["\"ferkit\""; 200_000].join(","));
        cx.update(|window, cx| {
            workspace.update(cx, |ws, cx| {
                ws.select_tool("json-format", false, window, cx);
                ws.primary_input.update(cx, |ed, cx| {
                    ed.set_value(huge_payload, window, cx);
                });
                ws.trigger_execute_immediate(window, cx);
                // Immediately supersede with small input so generation + cancellation guard fires
                ws.primary_input.update(cx, |ed, cx| {
                    ed.set_value(r#"{"superseded":true}"#.to_owned(), window, cx);
                });
                ws.trigger_execute_immediate(window, cx);
            });
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            assert!(ws.last_error.is_none());
            let out = ws.output_editor.read(cx).text().to_string();
            assert!(
                out.contains("\"superseded\": true"),
                "final output must reflect the latest superseded run, got: {out}"
            );
        });
    }

    fn decode_b64_for_test(s: &str) -> Vec<u8> {
        let mut out = Vec::new();
        let mut buf = 0u32;
        let mut bits = 0u32;
        for b in s.bytes() {
            let v = match b {
                b'A'..=b'Z' => (b - b'A') as u32,
                b'a'..=b'z' => (b - b'a' + 26) as u32,
                b'0'..=b'9' => (b - b'0' + 52) as u32,
                b'+' => 62,
                b'/' => 63,
                _ => continue,
            };
            buf = (buf << 6) | v;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push(((buf >> bits) & 0xFF) as u8);
            }
        }
        out
    }
}
