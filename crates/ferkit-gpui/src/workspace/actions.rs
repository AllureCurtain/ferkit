//! Workspace keyboard actions, command palette navigation, and multilingual search helpers.

use std::collections::HashMap;
use std::sync::Arc;

use ferkit_core::{fuzzy_match_indices, Tool};
use gpui_kit::*;

use crate::app::{PaletteConfirm, PaletteNext, PalettePrev};
use crate::i18n::localized_search_texts;
use crate::views::ToolViewLayout;
use crate::workspace::FerKitWorkspace;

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
        let is_two_pane = self
            .registry
            .get(self.active_tool_id)
            .is_some_and(|t| t.is_two_pane());
        ToolViewLayout::for_tool(self.active_tool_id, is_two_pane)
    }

    pub fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.help_open = false;
        self.settings_open = false;
        self.locale_menu_open = false;
        self.palette_open = true;
        self.palette_selected = 0;
        self.palette_results = self.registry.list().to_vec();
        self.palette_highlights.clear();
        self.palette_scroll.scroll_to_item(0);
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
                .registry
                .list()
                .iter()
                .cloned()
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
            for localized in localized_search_texts(id) {
                if let Some((s, _)) = fuzzy_match_indices(localized, trimmed) {
                    score = score.max(s.saturating_mul(3).saturating_add(2_000));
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
            self.palette_scroll.scroll_to_item(self.palette_selected);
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
            self.palette_scroll.scroll_to_item(self.palette_selected);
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
