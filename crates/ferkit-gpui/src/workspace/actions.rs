//! Workspace keyboard actions, command palette navigation, and multilingual search helpers.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use ferkit_core::{fuzzy_match_indices, Tool, ToolRegistry};
use gpui_kit::*;

use crate::app::{PaletteConfirm, PaletteNext, PalettePrev};
use crate::i18n::localized_search_texts;
use crate::views::ToolViewLayout;
use crate::workspace::FerKitWorkspace;

fn cached_localized_search_texts(
    registry: &ToolRegistry,
) -> &'static HashMap<&'static str, Vec<&'static str>> {
    static CACHE: OnceLock<HashMap<&'static str, Vec<&'static str>>> = OnceLock::new();
    CACHE.get_or_init(|| {
        registry
            .list()
            .iter()
            .map(|tool| {
                let id = tool.id();
                (id, localized_search_texts(id))
            })
            .collect()
    })
}

/// Single ranked command-palette match with UTF-32 character highlight indices.
pub(crate) struct PaletteSearchHit {
    pub tool: Arc<dyn Tool>,
    pub name_indices: Vec<u32>,
    pub id_indices: Vec<u32>,
}

impl FerKitWorkspace {
    pub fn pipeline_selected_step(&self) -> Option<usize> {
        self.pipeline_selected_step
    }

    pub fn active_layout(&self) -> ToolViewLayout {
        let tool = self.registry.get(self.active_tool_id);
        let is_two_pane = tool.as_ref().is_some_and(|t| t.is_two_pane());
        let supports_native_diff = tool.as_ref().is_some_and(|t| t.supports_native_diff());
        ToolViewLayout::for_tool(self.active_tool_id, is_two_pane, supports_native_diff)
    }

    pub fn toggle_options_expanded(&mut self, cx: &mut Context<Self>) {
        self.options_expanded = !self.options_expanded;
        cx.notify();
    }

    pub(crate) fn handle_key_capture(
        &mut self,
        keystroke: &Keystroke,
        is_down: bool,
        is_held: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(payload) = format_keystroke_event_json(keystroke, is_down, is_held) else {
            return;
        };
        self.pending_binary_file = None;
        self.suppress_editor_autorun = true;
        crate::workspace::replace_editor_text(&self.primary_input, payload, window, cx);
        self.suppress_editor_autorun = false;
        self.inputs_changed(true, false, window, cx);
        if !self.auto_run {
            self.trigger_execute_immediate(window, cx);
        }
    }

    fn default_palette_tools(&self) -> Vec<Arc<dyn Tool>> {
        let all = self.registry.list();
        let mut ordered = Vec::with_capacity(all.len());
        let mut seen = HashSet::with_capacity(all.len());

        for &fav_id in &self.favorite_tools {
            if let Some(tool) = self.registry.get(fav_id) {
                if seen.insert(tool.id()) {
                    ordered.push(tool);
                }
            }
        }
        for &recent_id in &self.recent_tools {
            if let Some(tool) = self.registry.get(recent_id) {
                if seen.insert(tool.id()) {
                    ordered.push(tool);
                }
            }
        }
        for tool in all {
            if seen.insert(tool.id()) {
                ordered.push(Arc::clone(tool));
            }
        }
        ordered
    }

    pub fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.help_open = false;
        self.settings_open = false;
        self.locale_menu_open = false;
        self.palette_open = true;
        self.palette_selected = 0;
        self.palette_results = self.default_palette_tools();
        self.palette_highlights.clear();
        self.palette_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.palette_input.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.focus(window, cx);
        });
        cx.notify();
    }

    pub fn close_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut changed = false;
        if self.help_open {
            self.help_open = false;
            self.persist_config();
            changed = true;
        }
        if self.palette_open {
            self.palette_open = false;
            self.focus_handle.focus(window, cx);
            changed = true;
        }
        if self.settings_open {
            self.settings_open = false;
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

    /// Searches all registered tools using `nucleo-matcher` across English IDs/names/aliases/
    /// keywords/summaries AND all localized names/summaries (zh-CN, zh-TW, ja, ko), returning
    /// each matched tool alongside character highlight indices for its displayed name and ID.
    pub(crate) fn search_tools_multilingual_with_highlights(
        &self,
        query: &str,
    ) -> Vec<PaletteSearchHit> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self
                .default_palette_tools()
                .into_iter()
                .map(|tool| PaletteSearchHit {
                    tool,
                    name_indices: Vec::new(),
                    id_indices: Vec::new(),
                })
                .collect();
        }

        let core_hits = self.registry.search_with_highlights(trimmed);
        let mut by_id: HashMap<&'static str, (u32, Vec<u32>)> =
            HashMap::with_capacity(core_hits.len());
        for hit in core_hits {
            by_id.insert(hit.tool.id(), (hit.score, hit.id_indices));
        }

        let localized_cache = cached_localized_search_texts(&self.registry);
        let mut ranked: Vec<(u32, usize, PaletteSearchHit)> = Vec::new();
        for (idx, tool) in self.registry.list().iter().enumerate() {
            let id = tool.id();
            let (mut score, id_indices) = by_id.remove(id).unwrap_or((0, Vec::new()));

            // Score localized names/summaries across all 5 locales with nucleo-matcher.
            let display_name = self.locale.tool_name(id, tool.name());
            let mut display_name_indices = Vec::new();
            if let Some((s, indices)) = fuzzy_match_indices(display_name, trimmed) {
                score = score.max(s.saturating_mul(4).saturating_add(3_500));
                display_name_indices = indices;
            }
            if let Some(texts) = localized_cache.get(id) {
                for &localized in texts {
                    if let Some((s, _)) = fuzzy_match_indices(localized, trimmed) {
                        score = score.max(s.saturating_mul(3).saturating_add(2_000));
                    }
                }
            }

            if score > 0 {
                ranked.push((
                    score,
                    idx,
                    PaletteSearchHit {
                        tool: Arc::clone(tool),
                        name_indices: display_name_indices,
                        id_indices,
                    },
                ));
            }
        }

        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        ranked.into_iter().map(|(_, _, hit)| hit).collect()
    }

    /// Searches all registered tools across English IDs/names/aliases/keywords AND all
    /// localized names/summaries (Chinese, Traditional Chinese, Japanese, Korean).
    #[cfg(test)]
    pub fn search_tools_multilingual(&self, query: &str) -> Vec<Arc<dyn Tool>> {
        self.search_tools_multilingual_with_highlights(query)
            .into_iter()
            .map(|hit| hit.tool)
            .collect()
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

    pub(crate) fn handle_palette_next(
        &mut self,
        _: &PaletteNext,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.palette_results.is_empty() {
            self.palette_selected = (self.palette_selected + 1) % self.palette_results.len();
            self.palette_scroll
                .scroll_to_item(self.palette_selected, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    pub(crate) fn handle_palette_prev(
        &mut self,
        _: &PalettePrev,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.palette_results.is_empty() {
            self.palette_selected = if self.palette_selected == 0 {
                self.palette_results.len() - 1
            } else {
                self.palette_selected - 1
            };
            self.palette_scroll
                .scroll_to_item(self.palette_selected, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    pub(crate) fn handle_palette_confirm(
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

pub(crate) fn format_keystroke_event_json(
    keystroke: &Keystroke,
    is_down: bool,
    is_held: bool,
) -> Option<String> {
    if keystroke.key.is_empty() {
        return None;
    }
    let mut modifiers = Vec::with_capacity(5);
    if keystroke.modifiers.control {
        modifiers.push("ctrl");
    }
    if keystroke.modifiers.alt {
        modifiers.push("alt");
    }
    if keystroke.modifiers.shift {
        modifiers.push("shift");
    }
    if keystroke.modifiers.platform {
        modifiers.push("meta");
    }
    if keystroke.modifiers.function {
        modifiers.push("fn");
    }
    let payload = serde_json::json!({
        "kind": if is_down { "down" } else { "up" },
        "key": keystroke.key,
        "modifiers": modifiers,
        "repeat": is_down && is_held,
    });
    serde_json::to_string_pretty(&payload).ok()
}
