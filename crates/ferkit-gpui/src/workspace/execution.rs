//! Background execution engine for atomic tools and multi-step recipe pipelines,
//! with generation gating, debounce, cancellation, diff parsing, and regex match decorations.

use std::ops::Range;
use std::time::{Duration, Instant};

use ferkit_core::{CancellationToken, Pipeline, ToolInput};
use gpui_kit::component::diff::DiffFile;
use gpui_kit::component::input::{RangeDecoration, RangeDecorationStyle};
use gpui_kit::*;

use crate::theme::{AUTO_RUN_DEBOUNCE_MS, PIPELINE_TARGET_ID};
use crate::views::editor_pane::DiffStats;
use crate::views::preview::parse_visual_preview;
use crate::views::ToolViewLayout;
use crate::workspace::options::default_options_for_tool;
use crate::workspace::FerKitWorkspace;

impl FerKitWorkspace {
    pub fn cancel_execution(&mut self, cx: &mut Context<Self>) {
        self.cancel_token.cancel();
        self.exec_generation = self.exec_generation.wrapping_add(1);
        self._exec_task = None;
        self._progress_task = None;
        self.is_running = false;
        cx.notify();
    }

    pub(super) fn invalidate_output(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_execution(cx);
        self.last_error = None;
        self.last_duration_ms = None;
        self.copied_feedback = false;
        self.saved_feedback = false;
        self.visual_preview = None;
        self.pipeline_traces.clear();
        self.pipeline_final_output.clear();
        if self.last_diff_stats.take().is_some() {
            self.diff_state
                .update(cx, |ds, cx| ds.set_files(Vec::new(), cx));
        }
        self.clear_regex_highlights(cx);
        if self.output_editor.read(cx).text().len() > 0 {
            self.output_editor
                .update(cx, |editor, cx| editor.set_value("", window, cx));
        }
    }

    pub fn schedule_debounced_execute(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.spawn_execution(Duration::from_millis(AUTO_RUN_DEBOUNCE_MS), window, cx);
    }

    pub fn trigger_execute_immediate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.spawn_execution(Duration::ZERO, window, cx);
    }

    fn spawn_execution(&mut self, debounce: Duration, window: &mut Window, cx: &mut Context<Self>) {
        self.invalidate_output(window, cx);
        let token = CancellationToken::new();
        self.cancel_token = token.clone();
        let generation = self.exec_generation;
        self.is_running = true;
        self.started_at = Instant::now();
        self.step_progress = Default::default();
        self._progress_task = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let running = this.update(cx, |ws, cx| {
                if !ws.is_running || ws.exec_generation != generation {
                    return false;
                }
                cx.notify();
                true
            });
            if !matches!(running, Ok(true)) {
                break;
            }
        }));
        self.copied_feedback = false;
        self.saved_feedback = false;
        cx.notify();

        if self.active_tool_id == PIPELINE_TARGET_ID {
            let registry = self.registry.clone();
            let progress = self.step_progress.clone();
            let steps_res = self.build_pipeline_steps();
            let input = match &self.pending_binary_file {
                Some(bin) => ToolInput::from_file(bin.path.clone()),
                None => ToolInput::from_rope(self.primary_input.read(cx).text().clone()),
            };

            self._exec_task = Some(cx.spawn_in(window, async move |this, cx| {
                let bg = cx.background_executor().clone();
                if !debounce.is_zero() {
                    bg.timer(debounce).await;
                    if token.is_cancelled() {
                        return;
                    }
                }
                let result = bg
                    .spawn(async move {
                        let steps = steps_res?;
                        if steps.is_empty() {
                            return Ok(ferkit_core::PipelineReport {
                                final_output: ferkit_core::ToolOutput::text(input.try_to_text()?),
                                steps: Vec::new(),
                                total_duration_us: 0,
                            });
                        }
                        Pipeline::from_steps(steps).execute_with_progress(
                            &registry,
                            &input,
                            &token,
                            true,
                            |step| progress.store(step, std::sync::atomic::Ordering::Relaxed),
                        )
                    })
                    .await;

                let _ = this.update_in(cx, |workspace, window, cx| {
                    if workspace.exec_generation != generation {
                        return;
                    }
                    workspace.is_running = false;
                    match result {
                        Ok(report) => {
                            workspace.last_duration_ms =
                                Some((report.total_duration_us as f64) / 1000.0);
                            workspace.last_error = None;
                            workspace.visual_preview = None;
                            workspace.pipeline_traces = report.steps;
                            workspace.pipeline_final_output = report.final_output.text;
                            if let Some(sel) = workspace.pipeline_selected_step {
                                if sel >= workspace.pipeline_traces.len() {
                                    workspace.pipeline_selected_step = None;
                                }
                            }
                            workspace.refresh_pipeline_output_view(window, cx);
                        }
                        Err(err) if err.is_cancelled() => {}
                        Err(err) => {
                            workspace.last_error = Some(err.to_string());
                            workspace.visual_preview = None;
                        }
                    }
                    cx.notify();
                });
            }));
            return;
        }

        let Some(tool) = self.registry.get(self.active_tool_id) else {
            self.is_running = false;
            return;
        };

        let options = self
            .option_values
            .get(self.active_tool_id)
            .cloned()
            .unwrap_or_else(|| default_options_for_tool(tool.as_ref()));

        let files = if self.active_layout().is_two_pane() {
            (self.pending_binary_file.clone(), self.right_file.clone())
        } else {
            (None, None)
        };
        let input = match self.active_layout() {
            ToolViewLayout::SideBySideDiff | ToolViewLayout::TwoPaneCompare => {
                ToolInput::from_rope_pair(
                    self.primary_input.read(cx).text().clone(),
                    self.secondary_input.read(cx).text().clone(),
                )
            }
            ToolViewLayout::DualPaneTransform | ToolViewLayout::PipelineCanvas => {
                match &self.pending_binary_file {
                    Some(bin) => ToolInput::from_file(bin.path.clone()),
                    None => ToolInput::from_rope(self.primary_input.read(cx).text().clone()),
                }
            }
        };

        let tool_id = tool.id();
        let preview_kind = tool.preview_kind(&options);
        let svg_renderer = cx.svg_renderer();
        self._exec_task = Some(cx.spawn_in(window, async move |this, cx| {
            let bg = cx.background_executor().clone();
            if !debounce.is_zero() {
                bg.timer(debounce).await;
                if token.is_cancelled() {
                    return;
                }
            }

            let result = bg
                .spawn(async move {
                    let started = Instant::now();
                    let res = super::io::resolve_pair(input, files, &token)
                        .and_then(|input| tool.execute(&input, &options, &token));
                    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
                    // Parse diff files and visual previews on the background worker thread to avoid blocking UI frames.
                    let parsed_diff_files = if tool_id == "text-diff" {
                        res.as_ref()
                            .ok()
                            .map(|out| DiffFile::parse(&out.text).unwrap_or_default())
                    } else {
                        None
                    };
                    let parsed_visual_preview = res.as_ref().ok().and_then(|out| {
                        parse_visual_preview(preview_kind, &out.text, &svg_renderer)
                    });
                    (res, elapsed_ms, parsed_diff_files, parsed_visual_preview)
                })
                .await;

            let _ = this.update_in(cx, |workspace, window, cx| {
                if workspace.exec_generation != generation {
                    return;
                }
                workspace.is_running = false;
                let (res, elapsed_ms, parsed_diff_files, parsed_visual_preview) = result;

                match res {
                    Ok(output) => {
                        workspace.last_duration_ms = Some(elapsed_ms);
                        workspace.last_error = None;
                        workspace.visual_preview = parsed_visual_preview;

                        if tool_id == "text-diff" {
                            workspace.last_diff_stats =
                                output.structured.as_ref().map(|v| DiffStats {
                                    additions: v
                                        .get("additions")
                                        .and_then(|x| x.as_u64())
                                        .unwrap_or(0)
                                        as usize,
                                    removals: v
                                        .get("removals")
                                        .and_then(|x| x.as_u64())
                                        .unwrap_or(0)
                                        as usize,
                                    hunks: v.get("hunks").and_then(|x| x.as_u64()).unwrap_or(0)
                                        as usize,
                                });
                            let files = parsed_diff_files.unwrap_or_default();
                            workspace.diff_state.update(cx, |ds, cx| {
                                ds.set_files(files, cx);
                            });
                        } else {
                            workspace.last_diff_stats = None;
                        }

                        if tool_id == "regex-test" {
                            let ranges = extract_regex_ranges(output.structured.as_ref());
                            workspace.apply_regex_highlights(ranges, cx);
                        } else {
                            workspace.clear_regex_highlights(cx);
                        }

                        workspace.output_editor.update(cx, |state, cx| {
                            state.set_value(output.text, window, cx);
                        });
                    }
                    Err(err) if err.is_cancelled() => {}
                    Err(err) => {
                        workspace.last_duration_ms = None;
                        workspace.last_error = Some(err.to_string());
                        workspace.last_diff_stats = None;
                        workspace.visual_preview = None;
                        if tool_id == "text-diff" {
                            workspace.diff_state.update(cx, |ds, cx| {
                                ds.set_files(Vec::new(), cx);
                            });
                        }
                        if tool_id == "regex-test" {
                            workspace.clear_regex_highlights(cx);
                        }
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(crate) fn apply_regex_highlights(
        &mut self,
        ranges: Vec<Range<usize>>,
        cx: &mut Context<Self>,
    ) {
        self.regex_match_count = Some(ranges.len());
        let decorations: Vec<RangeDecoration> = ranges
            .into_iter()
            .filter(|r| !r.is_empty())
            .map(|r| RangeDecoration::new(r).with_style(RangeDecorationStyle::Fill))
            .collect();
        self.regex_decorations.set(decorations, cx);
    }

    pub(crate) fn clear_regex_highlights(&mut self, cx: &mut Context<Self>) {
        if self.regex_match_count.is_some() {
            self.regex_match_count = None;
            self.regex_decorations.clear(cx);
        }
    }
}

fn extract_regex_ranges(structured: Option<&serde_json::Value>) -> Vec<Range<usize>> {
    let Some(arr) = structured
        .and_then(|v| v.get("matches"))
        .and_then(|m| m.as_array())
    else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let start = item.get("start")?.as_u64()? as usize;
            let end = item.get("end")?.as_u64()? as usize;
            (end >= start).then_some(start..end)
        })
        .collect()
}
