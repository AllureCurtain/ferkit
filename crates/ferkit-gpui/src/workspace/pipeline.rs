//! Visual CyberChef-style Recipe Pipeline state, arbitrary 112-tool picker, per-step options,
//! intermediate output inspection, and `ferkit pipe` CLI command generation.

use ferkit_core::{Pipeline, PipelineStep, ToolError, ToolRegistry};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::select::{SearchableVec, SelectItem};
use gpui_kit::*;

use crate::config::SavedPipelineRecipe;
use crate::i18n::{tool_matches_localized_query, Locale};
use crate::workspace::FerKitWorkspace;

/// Searchable dropdown item representing any registered tool that can be appended to a recipe.
#[derive(Clone, Debug)]
pub struct PipelineToolOption {
    pub id: &'static str,
    pub label: SharedString,
}

impl SelectItem for PipelineToolOption {
    type Value = &'static str;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.id
    }

    fn matches(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        q.is_empty()
            || self.id.to_lowercase().contains(&q)
            || self.label.to_lowercase().contains(&q)
            || tool_matches_localized_query(self.id, &q)
    }
}

pub(crate) fn build_pipeline_tool_choices(
    registry: &ToolRegistry,
    locale: Locale,
) -> SearchableVec<PipelineToolOption> {
    let items: Vec<PipelineToolOption> = registry
        .list()
        .iter()
        .map(|tool| {
            let display = locale.tool_name(tool.id(), tool.name());
            PipelineToolOption {
                id: tool.id(),
                label: SharedString::from(format!("{display} ({})", tool.id())),
            }
        })
        .collect();
    SearchableVec::new(items)
}

impl FerKitWorkspace {
    pub(crate) fn build_pipeline_steps(&self) -> Result<Vec<PipelineStep>, ToolError> {
        let mut built = Vec::with_capacity(self.pipeline_steps.len());
        for (idx, tool_id) in self.pipeline_steps.iter().enumerate() {
            let raw_arg = self
                .pipeline_step_args
                .get(idx)
                .map(String::as_str)
                .unwrap_or("");
            let raw_options =
                Pipeline::parse_step_options(raw_arg).map_err(|err| ToolError::PipelineStep {
                    step: idx + 1,
                    tool: tool_id.clone(),
                    source: Box::new(err),
                })?;
            built.push(PipelineStep {
                tool_id: tool_id.clone(),
                raw_options,
            });
        }
        Ok(built)
    }

    pub fn pipeline_cli_command(&self) -> String {
        let steps: Vec<PipelineStep> = self
            .pipeline_steps
            .iter()
            .enumerate()
            .map(|(idx, id)| {
                let raw_arg = self
                    .pipeline_step_args
                    .get(idx)
                    .map(String::as_str)
                    .unwrap_or("");
                let raw_options = Pipeline::parse_step_options(raw_arg).unwrap_or_default();
                PipelineStep {
                    tool_id: id.clone(),
                    raw_options,
                }
            })
            .collect();
        let recipe = Pipeline::from_steps(steps).to_recipe_string();
        if recipe.is_empty() {
            "ferkit pipe \"\"".to_owned()
        } else {
            let single_quote_safe = recipe.replace('\'', "'\"'\"'");
            format!("ferkit pipe '{single_quote_safe}'")
        }
    }

    pub(crate) fn rebuild_pipeline_arg_inputs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pipeline_arg_inputs.clear();
        self._pipeline_arg_subs.clear();

        while self.pipeline_step_args.len() < self.pipeline_steps.len() {
            self.pipeline_step_args.push(String::new());
        }
        self.pipeline_step_args.truncate(self.pipeline_steps.len());

        let locale = self.locale;
        for idx in 0..self.pipeline_steps.len() {
            let tool_id = &self.pipeline_steps[idx];
            let hint = self
                .registry
                .get(tool_id)
                .map(|t| {
                    let keys: Vec<&str> = t.options_schema().into_iter().map(|s| s.key).collect();
                    if keys.is_empty() {
                        locale.no_parameters().to_owned()
                    } else {
                        locale.options_key_val_hint(&keys.join(", "))
                    }
                })
                .unwrap_or_else(|| "key=value".to_owned());
            let initial = self.pipeline_step_args[idx].clone();

            let input = cx.new(|cx| {
                let mut state = InputState::new(window, cx).placeholder(hint);
                if !initial.is_empty() {
                    state.set_value(initial, window, cx);
                }
                state
            });

            let sub = cx.subscribe_in(&input, window, move |this, ent, ev, window, cx| {
                if matches!(ev, InputEvent::Change) {
                    let val = ent.read(cx).value().to_string();
                    this.set_pipeline_step_arg(idx, val, window, cx);
                }
            });

            self.pipeline_arg_inputs.push(input);
            self._pipeline_arg_subs.push(sub);
        }
    }

    pub fn set_pipeline_step_arg(
        &mut self,
        index: usize,
        raw_args: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(slot) = self.pipeline_step_args.get_mut(index) {
            *slot = raw_args;
            self.pipeline_cli_copied = false;
            self.persist_config();
            if self.auto_run {
                self.schedule_debounced_execute(window, cx);
            } else {
                cx.notify();
            }
        }
    }

    pub fn pipeline_select_step(
        &mut self,
        step_idx: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pipeline_selected_step = step_idx.filter(|&i| i < self.pipeline_steps.len());
        self.refresh_pipeline_output_view(window, cx);
        cx.notify();
    }

    pub(crate) fn refresh_pipeline_output_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = match self.pipeline_selected_step {
            Some(idx) => self
                .pipeline_traces
                .get(idx)
                .map(|tr| tr.output_text.clone())
                .unwrap_or_else(|| self.pipeline_final_output.clone()),
            None => self.pipeline_final_output.clone(),
        };
        self.output_editor.update(cx, |state, cx| {
            state.set_value(text, window, cx);
        });
    }

    pub fn pipeline_add_step(
        &mut self,
        tool_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tool) = self.registry.get(tool_id) {
            self.pipeline_steps.push(tool.id().to_owned());
            self.pipeline_step_args.push(String::new());
            self.pipeline_cli_copied = false;
            self.rebuild_pipeline_arg_inputs(window, cx);
            self.persist_config();
            if self.auto_run {
                self.trigger_execute_immediate(window, cx);
            } else {
                cx.notify();
            }
        }
    }

    pub fn pipeline_remove_step(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index < self.pipeline_steps.len() {
            self.pipeline_steps.remove(index);
            if index < self.pipeline_step_args.len() {
                self.pipeline_step_args.remove(index);
            }
            if self.pipeline_selected_step == Some(index) {
                self.pipeline_selected_step = None;
            } else if let Some(sel) = self.pipeline_selected_step {
                if sel > index {
                    self.pipeline_selected_step = Some(sel - 1);
                }
            }
            self.pipeline_cli_copied = false;
            self.rebuild_pipeline_arg_inputs(window, cx);
            self.persist_config();
            if self.auto_run {
                self.trigger_execute_immediate(window, cx);
            } else {
                cx.notify();
            }
        }
    }

    pub fn pipeline_move_step(
        &mut self,
        from: usize,
        to: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if from < self.pipeline_steps.len() && to < self.pipeline_steps.len() {
            self.pipeline_steps.swap(from, to);
            if from < self.pipeline_step_args.len() && to < self.pipeline_step_args.len() {
                self.pipeline_step_args.swap(from, to);
            }
            if self.pipeline_selected_step == Some(from) {
                self.pipeline_selected_step = Some(to);
            } else if self.pipeline_selected_step == Some(to) {
                self.pipeline_selected_step = Some(from);
            }
            self.pipeline_cli_copied = false;
            self.rebuild_pipeline_arg_inputs(window, cx);
            self.persist_config();
            if self.auto_run {
                self.trigger_execute_immediate(window, cx);
            } else {
                cx.notify();
            }
        }
    }

    pub fn pipeline_clear_steps(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pipeline_steps.clear();
        self.pipeline_step_args.clear();
        self.pipeline_traces.clear();
        self.pipeline_final_output.clear();
        self.pipeline_selected_step = None;
        self.pipeline_cli_copied = false;
        self.rebuild_pipeline_arg_inputs(window, cx);
        self.persist_config();
        if self.auto_run {
            self.trigger_execute_immediate(window, cx);
        } else {
            self.output_editor.update(cx, |state, cx| {
                state.set_value("", window, cx);
            });
            cx.notify();
        }
    }

    pub fn copy_pipeline_cli(&mut self, cx: &mut Context<Self>) {
        if !self.options.enable_clipboard {
            return;
        }
        let cmd = self.pipeline_cli_command();
        if let Ok(mut cb) = arboard::Clipboard::new() {
            if cb.set_text(cmd).is_ok() {
                self.pipeline_cli_copied = true;
                cx.notify();
            }
        }
    }

    pub fn pipeline_save_current_recipe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pipeline_steps.is_empty() {
            return;
        }
        let raw_name = self
            .pipeline_recipe_name_input
            .read(cx)
            .value()
            .trim()
            .to_owned();
        let name = if raw_name.is_empty() {
            let auto = self.pipeline_steps.join(" → ");
            if auto.chars().count() > 32 {
                let truncated: String = auto.chars().take(31).collect();
                format!("{truncated}…")
            } else {
                auto
            }
        } else {
            raw_name
        };

        let mut step_args = self.pipeline_step_args.clone();
        step_args.resize(self.pipeline_steps.len(), String::new());
        let recipe = SavedPipelineRecipe {
            name: name.clone(),
            steps: self.pipeline_steps.clone(),
            step_args,
        }
        .sanitized(&self.registry);

        if let Some(pos) = self
            .saved_recipes
            .iter()
            .position(|existing| existing.name.eq_ignore_ascii_case(&name))
        {
            self.saved_recipes.remove(pos);
        }
        self.saved_recipes.insert(0, recipe);
        self.saved_recipes.truncate(30);

        self.pipeline_recipe_name_input.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        self.persist_config();
        cx.notify();
    }

    pub fn pipeline_load_recipe(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(recipe) = self.saved_recipes.get(index).cloned() else {
            return;
        };
        let mut steps = Vec::new();
        let mut step_args = Vec::new();
        for (idx, tool_id) in recipe.steps.into_iter().enumerate() {
            if self.registry.get(&tool_id).is_some() {
                steps.push(tool_id);
                step_args.push(recipe.step_args.get(idx).cloned().unwrap_or_default());
            }
        }
        if steps.is_empty() {
            return;
        }
        self.pipeline_steps = steps;
        self.pipeline_step_args = step_args;
        self.pipeline_selected_step = None;
        self.pipeline_cli_copied = false;
        self.rebuild_pipeline_arg_inputs(window, cx);
        self.persist_config();
        if self.auto_run {
            self.trigger_execute_immediate(window, cx);
        } else {
            cx.notify();
        }
    }

    pub fn pipeline_delete_recipe(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.saved_recipes.len() {
            self.saved_recipes.remove(index);
            self.persist_config();
            cx.notify();
        }
    }
}
