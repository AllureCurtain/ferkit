//! Dynamic per-tool option state, syntax highlighter routing, and schema-driven input builders.

use std::collections::HashMap;

use ferkit_core::{OptionKind, OptionValue, Tool, ToolOptions, ToolRegistry};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::select::{SearchableVec, SelectEvent, SelectItem, SelectState};
use gpui_kit::component::{h_flex, ActiveTheme as _, IndexPath};
use gpui_kit::*;

use crate::theme::resolve_syntax_languages;
use crate::workspace::FerKitWorkspace;

/// Choices above this count render as a searchable dropdown [`Select`] instead of segmented pills.
pub const SELECT_DROPDOWN_THRESHOLD: usize = 5;

/// Localized dropdown item for schema-driven `OptionKind::Select` controls.
///
/// Renders the concise localized label inside the compact toolbar trigger (`title`) so triggers
/// never clip with redundant parentheticals, while showing both the localized label and the muted
/// CLI key inside the expanded dropdown menu (`render`) and matching both during search (`matches`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionSelectChoice {
    pub raw_value: &'static str,
    pub display_label: SharedString,
}

impl SelectItem for OptionSelectChoice {
    type Value = &'static str;

    fn title(&self) -> SharedString {
        self.display_label.clone()
    }

    fn render(&self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.display_label.as_ref() == self.raw_value {
            div()
                .w_full()
                .truncate()
                .child(self.display_label.clone())
                .into_any_element()
        } else {
            let muted = cx.theme().muted_foreground;
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().min_w_0().truncate().child(self.display_label.clone()))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_xs()
                        .text_color(muted)
                        .child(self.raw_value),
                )
                .into_any_element()
        }
    }

    fn value(&self) -> &Self::Value {
        &self.raw_value
    }

    fn matches(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        q.is_empty()
            || self.raw_value.to_lowercase().contains(&q)
            || self.display_label.to_lowercase().contains(&q)
    }
}

pub(crate) fn default_options_for_tool(tool: &dyn Tool) -> ToolOptions {
    ToolOptions::from_defaults(&tool.options_schema())
}

pub(crate) fn default_options_map(registry: &ToolRegistry) -> HashMap<&'static str, ToolOptions> {
    let mut map = HashMap::new();
    for tool in registry.list() {
        map.insert(tool.id(), default_options_for_tool(tool.as_ref()));
    }
    map
}

impl FerKitWorkspace {
    pub(crate) fn current_highlighter_pair(&self) -> (&'static str, &'static str) {
        resolve_syntax_languages(
            &self.registry,
            self.active_tool_id,
            self.option_values.get(self.active_tool_id),
        )
    }

    pub(crate) fn sync_editor_highlighters(&mut self, cx: &mut Context<Self>) {
        let (in_lang, out_lang) = self.current_highlighter_pair();

        self.primary_input.update(cx, |state, cx| {
            state.set_highlighter(in_lang, cx);
        });
        self.secondary_input.update(cx, |state, cx| {
            state.set_highlighter(in_lang, cx);
        });
        self.output_editor.update(cx, |state, cx| {
            state.set_highlighter(out_lang, cx);
        });
    }

    pub fn set_bool_option(
        &mut self,
        key: &'static str,
        value: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editing_step.is_some() {
            self.set_step_option(key, OptionValue::Bool(value), window, cx);
            return;
        }
        let active_id = self.active_tool_id;
        let opts = self.option_values.entry(active_id).or_default();
        opts.insert(key, OptionValue::Bool(value));
        let snapshot = opts.clone();
        self.record_saved_tool_options(active_id, &snapshot);
        self.persist_config();
        if self.auto_run {
            self.trigger_execute_immediate(window, cx);
        } else {
            self.invalidate_output(window, cx);
        }
    }

    #[cfg(test)]
    pub fn set_int_option(
        &mut self,
        key: &'static str,
        value: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_int_option_inner(key, value, true, window, cx);
    }

    fn set_int_option_inner(
        &mut self,
        key: &'static str,
        value: i64,
        sync_input: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clamped = self
            .option_tool()
            .and_then(|t| {
                t.options_schema()
                    .into_iter()
                    .find(|s| s.key == key)
                    .map(|s| match s.kind {
                        OptionKind::Int { min, max } => {
                            let mut v = value;
                            if let Some(lo) = min {
                                v = v.max(lo);
                            }
                            if let Some(hi) = max {
                                v = v.min(hi);
                            }
                            v
                        }
                        _ => value,
                    })
            })
            .unwrap_or(value);

        if self.editing_step.is_some() {
            self.set_step_option(key, OptionValue::Int(clamped), window, cx);
            return;
        }
        let active_id = self.active_tool_id;
        let opts = self.option_values.entry(active_id).or_default();
        opts.insert(key, OptionValue::Int(clamped));
        let snapshot = opts.clone();
        self.record_saved_tool_options(active_id, &snapshot);
        self.persist_config();

        if sync_input {
            if let Some(int_input) = self.int_option_inputs.get(key).cloned() {
                let target_text = clamped.to_string();
                if int_input.read(cx).value().as_ref() != target_text.as_str() {
                    int_input.update(cx, |state, cx| {
                        state.set_value(target_text, window, cx);
                    });
                }
            }
        }

        if self.auto_run {
            self.schedule_debounced_execute(window, cx);
        } else {
            self.invalidate_output(window, cx);
        }
    }

    pub fn set_text_option(
        &mut self,
        key: &'static str,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_string_option_inner(key, value, false, window, cx);
    }

    pub fn set_select_option(
        &mut self,
        key: &'static str,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_string_option_inner(key, value, true, window, cx);
    }

    fn set_string_option_inner(
        &mut self,
        key: &'static str,
        value: String,
        immediate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editing_step.is_some() {
            self.set_step_option(key, OptionValue::Text(value), window, cx);
            return;
        }
        let active_id = self.active_tool_id;
        let is_secret = self
            .registry
            .get(active_id)
            .is_some_and(|t| t.options_schema().iter().any(|s| s.key == key && s.secret));
        let opts = self.option_values.entry(active_id).or_default();
        opts.insert(key, OptionValue::Text(value));
        if !is_secret {
            let snapshot = opts.clone();
            self.record_saved_tool_options(active_id, &snapshot);
            self.persist_config();
        }
        if matches!(
            key,
            "from"
                | "to"
                | "target"
                | "format"
                | "direction"
                | "mode"
                | "render"
                | "language"
                | "preset"
                | "output"
        ) {
            self.sync_editor_highlighters(cx);
        }
        if self.auto_run {
            if immediate {
                self.trigger_execute_immediate(window, cx);
            } else {
                self.schedule_debounced_execute(window, cx);
            }
        } else {
            self.invalidate_output(window, cx);
        }
    }

    pub(super) fn option_tool(&self) -> Option<std::sync::Arc<dyn Tool>> {
        if let Some(idx) = self.editing_step {
            return self.registry.get(self.pipeline_steps.get(idx)?);
        }
        self.registry.get(self.active_tool_id)
    }

    /// Rebuilds schema-driven `InputState` (text & numeric) and `SelectState` (large dropdown)
    /// entities for the currently active tool in the active tab.
    pub(crate) fn rebuild_option_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.text_option_inputs.clear();
        self.int_option_inputs.clear();
        self.select_option_states.clear();
        self._option_subs.clear();

        let Some(tool) = self.option_tool() else {
            return;
        };
        let current_opts = if let Some(idx) = self.editing_step {
            let parsed = ferkit_core::Pipeline::parse_step_options(&self.pipeline_step_args[idx])
                .and_then(|pairs| {
                    ToolOptions::from_pairs(
                        &tool.options_schema(),
                        pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())),
                    )
                });
            match parsed {
                Ok(opts) => {
                    self.step_options = opts.clone();
                    opts
                }
                Err(err) => {
                    self.editing_step = None;
                    self.last_error = Some(err.to_string());
                    return;
                }
            }
        } else {
            self.option_values
                .entry(self.active_tool_id)
                .or_insert_with(|| default_options_for_tool(tool.as_ref()))
                .clone()
        };
        let locale = self.locale;
        for spec in tool.options_schema() {
            let key = spec.key;
            match spec.kind {
                OptionKind::Text => {
                    let default_val = spec.default.as_str().unwrap_or("");
                    let initial = current_opts.get_str(key, default_val).to_owned();
                    let desc = locale.option_description(key, spec.description);
                    let secret = spec.secret;

                    let input = cx.new(|cx| {
                        let mut state =
                            InputState::new(window, cx).placeholder(desc).masked(secret);
                        if !initial.is_empty() {
                            state.set_value(initial, window, cx);
                        }
                        state
                    });

                    let sub = cx.subscribe_in(&input, window, move |this, ent, ev, window, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = ent.read(cx).value().to_string();
                            this.set_text_option(key, val, window, cx);
                        }
                    });

                    self.text_option_inputs.insert(key.to_owned(), input);
                    self._option_subs.push(sub);
                }
                OptionKind::Int { min, max } => {
                    let default_int = spec.default.as_i64().unwrap_or(0);
                    let initial = current_opts.get_i64(key, default_int);
                    let desc = locale.option_description(key, spec.description);

                    let input = cx.new(|cx| {
                        let mut state = InputState::new(window, cx).placeholder(desc).step(1.0);
                        if let Some(lo) = min {
                            state = state.min(lo as f64);
                        }
                        if let Some(hi) = max {
                            state = state.max(hi as f64);
                        }
                        state.set_value(initial.to_string(), window, cx);
                        state
                    });

                    let sub = cx.subscribe_in(&input, window, move |this, ent, ev, window, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let raw = ent.read(cx).value().to_string();
                            if let Ok(parsed) = raw.trim().parse::<i64>() {
                                this.set_int_option_inner(key, parsed, false, window, cx);
                            }
                        }
                    });

                    self.int_option_inputs.insert(key.to_owned(), input);
                    self._option_subs.push(sub);
                }
                OptionKind::Select { choices } if choices.len() > SELECT_DROPDOWN_THRESHOLD => {
                    let default_str = spec.default.as_str().unwrap_or("");
                    let current = current_opts.get_str(key, default_str);
                    let items: Vec<OptionSelectChoice> = choices
                        .iter()
                        .map(|&c| OptionSelectChoice {
                            raw_value: c,
                            display_label: SharedString::from(locale.option_choice_label(c)),
                        })
                        .collect();
                    let selected_idx = choices
                        .iter()
                        .position(|&c| c == current)
                        .map(IndexPath::new);

                    let select = cx.new(|cx| {
                        SelectState::new(SearchableVec::new(items), selected_idx, window, cx)
                            .searchable(true)
                    });

                    let sub = cx.subscribe_in(&select, window, move |this, _, ev, window, cx| {
                        if let SelectEvent::Confirm(Some(chosen)) = ev {
                            this.set_select_option(key, (*chosen).to_owned(), window, cx);
                        }
                    });

                    self.select_option_states.insert(key.to_owned(), select);
                    self._option_subs.push(sub);
                }
                OptionKind::Bool | OptionKind::Select { .. } => {}
            }
        }
    }
}
