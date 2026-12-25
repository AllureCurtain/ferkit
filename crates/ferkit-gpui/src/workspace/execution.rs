//! Background execution engine for atomic tools and multi-step recipe pipelines,
//! with generation gating, debounce, cancellation, diff parsing, and regex match decorations.

use std::collections::BTreeMap;
use std::io::Read as _;
use std::ops::Range;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ferkit_core::{BinarySource, CancellationToken, OptionValue, Pipeline, ToolInput, ToolOptions};
use gpui_kit::component::diff::DiffFile;
use gpui_kit::component::input::{RangeDecoration, RangeDecorationStyle};
use gpui_kit::*;

use crate::config::{format_step_arg_pair, ExecutionHistoryEntry, MAX_EXECUTION_HISTORY};
use crate::theme::{AUTO_RUN_DEBOUNCE_MS, PIPELINE_TARGET_ID};
use crate::views::editor_pane::DiffStats;
use crate::views::preview::{
    decode_base64_payload, decode_data_uri_image, output_preview_for_tool,
};
use crate::views::ToolViewLayout;
use crate::workspace::options::default_options_for_tool;
use crate::workspace::{replace_editor_text, FerKitWorkspace};

const MAX_SOURCE_IMAGE_BYTES: usize = 64 * 1024 * 1024;

fn needs_source_image_preview(tool_id: &str) -> bool {
    matches!(
        tool_id,
        "image-crop" | "image-diff" | "image-compress" | "color-blindness" | "image-watermark"
    )
}

fn read_file_capped(path: &Path) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    file.take(MAX_SOURCE_IMAGE_BYTES as u64 + 1)
        .read_to_end(&mut buf)
        .ok()?;
    (!buf.is_empty() && buf.len() <= MAX_SOURCE_IMAGE_BYTES).then_some(buf)
}

fn decode_inline_image_bytes(raw: &str) -> Option<Vec<u8>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bytes = decode_data_uri_image(trimmed)
        .map(|(_, bytes)| bytes)
        .or_else(|| decode_base64_payload(trimmed))?;
    (!bytes.is_empty() && bytes.len() <= MAX_SOURCE_IMAGE_BYTES).then_some(bytes)
}

fn extract_source_image_bytes(input: &ToolInput) -> Option<Vec<u8>> {
    match input {
        ToolInput::Bytes(b) => {
            (!b.is_empty() && b.len() <= MAX_SOURCE_IMAGE_BYTES).then(|| b.clone())
        }
        ToolInput::File(path) => read_file_capped(path),
        ToolInput::BinaryPair { left, .. } => match left {
            BinarySource::Bytes(b) => {
                (!b.is_empty() && b.len() <= MAX_SOURCE_IMAGE_BYTES).then(|| b.clone())
            }
            BinarySource::File(path) => read_file_capped(path),
        },
        ToolInput::Text(s) => decode_inline_image_bytes(s),
        ToolInput::Rope(r) => {
            if r.len() > MAX_SOURCE_IMAGE_BYTES * 2 {
                return None;
            }
            decode_inline_image_bytes(&r.to_string())
        }
        ToolInput::Pair { left, .. } => decode_inline_image_bytes(left),
        ToolInput::RopePair { left, .. } => {
            if left.len() > MAX_SOURCE_IMAGE_BYTES * 2 {
                return None;
            }
            decode_inline_image_bytes(&left.to_string())
        }
        ToolInput::Empty | ToolInput::Stdin | ToolInput::MultiFile(_) | ToolInput::Directory(_) => {
            None
        }
    }
}

#[derive(Clone)]
pub(crate) struct ChangeRange {
    report: Range<usize>,
    sources: Option<[Range<usize>; 2]>,
}

fn source_ranges(change: &serde_json::Value) -> Option<[Range<usize>; 2]> {
    let range = |side: &str| {
        let value = &change[side];
        Some(value["start"].as_u64()? as usize..value["end"].as_u64()? as usize)
    };
    Some([range("left")?, range("right")?])
}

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
        self.json_tree = None;
        self.data_grid = None;
        self.change_ranges.clear();
        self.encoded_output = None;
        self.pipeline_traces.clear();
        self.pipeline_final_output.clear();
        if self.last_diff_stats.take().is_some() {
            self.diff_state
                .update(cx, |ds, cx| ds.set_files(Vec::new(), cx));
        }
        self.clear_regex_highlights(cx);
        if self.output_editor.read(cx).text().len() > 0 {
            replace_editor_text(&self.output_editor, "", window, cx);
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
                            workspace.encoded_output = export_bytes(report.final_output.binary);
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

        let exec_tool_id = tool.id();
        let options = self
            .option_values
            .get(self.active_tool_id)
            .cloned()
            .unwrap_or_else(|| default_options_for_tool(tool.as_ref()));
        let recorded_options = options.clone();

        let files = if self.active_layout().is_two_pane() {
            (self.pending_binary_file.clone(), self.right_file.clone())
        } else {
            (None, None)
        };
        let accepts_directory = tool.accepts_directory();
        let input = match self.active_layout() {
            ToolViewLayout::SideBySideDiff | ToolViewLayout::TwoPaneCompare => {
                ToolInput::from_rope_pair(
                    self.primary_input.read(cx).text().clone(),
                    self.secondary_input.read(cx).text().clone(),
                )
            }
            ToolViewLayout::DualPaneTransform | ToolViewLayout::PipelineCanvas => {
                if !self.pending_multi_files.is_empty() && tool.accepts_multi_file_manifest() {
                    ToolInput::from_multi_file(
                        self.pending_multi_files
                            .iter()
                            .map(|f| f.path.clone())
                            .collect(),
                    )
                } else {
                    match &self.pending_binary_file {
                        Some(bin) => ToolInput::from_file(bin.path.clone()),
                        None => ToolInput::from_rope(self.primary_input.read(cx).text().clone()),
                    }
                }
            }
        };

        let supports_json_tree = tool.supports_json_tree();
        let supports_native_diff = tool.supports_native_diff();
        let supports_change_jump = tool.supports_change_jump();
        let supports_range_highlights = tool.supports_range_highlights();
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
                    let mut tree = None;
                    let mut source_image_bytes = None;
                    let input = match input {
                        ToolInput::File(path) if accepts_directory && path.is_dir() => {
                            ToolInput::from_directory(path)
                        }
                        other => other,
                    };
                    let mut res =
                        super::io::resolve_pair(input, files, tool.accepts_binary_pair(), &token)
                            .and_then(|input| {
                                let output = tool.execute(&input, &options, &token)?;
                                if needs_source_image_preview(exec_tool_id) {
                                    source_image_bytes = extract_source_image_bytes(&input);
                                }
                                if supports_json_tree
                                    && options.get_str("action", "children") == "children"
                                    && options.get_str("pointer", "").is_empty()
                                {
                                    tree = super::json_tree::JsonTree::parse(
                                        &input.try_borrow_text()?,
                                        &options,
                                        &token,
                                    )
                                    .map(std::sync::Arc::new);
                                }
                                Ok(output)
                            });
                    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
                    // Parse diff files and visual previews on the background worker thread to avoid blocking UI frames.
                    let parsed_diff_files = if supports_native_diff {
                        res.as_ref()
                            .ok()
                            .map(|out| DiffFile::parse(&out.text).unwrap_or_default())
                    } else {
                        None
                    };
                    let parsed_visual_preview = res.as_mut().ok().and_then(|out| {
                        output_preview_for_tool(
                            exec_tool_id,
                            out,
                            preview_kind,
                            source_image_bytes.as_deref(),
                            &svg_renderer,
                        )
                    });
                    let grid = res
                        .as_ref()
                        .ok()
                        .and_then(|out| super::data_grid::DataGrid::parse(out, &token));
                    let mut ranges = Vec::new();
                    if supports_change_jump {
                        if let Ok(out) = &res {
                            let mut offset = 0;
                            for line in out.text.split_inclusive('\n') {
                                if line.starts_with('@') {
                                    let sources = out
                                        .structured
                                        .as_ref()
                                        .and_then(|data| data["changes"].get(ranges.len()))
                                        .and_then(source_ranges);
                                    ranges.push(ChangeRange {
                                        report: offset..offset + line.trim_end().len(),
                                        sources,
                                    });
                                }
                                offset += line.len();
                            }
                        }
                    }
                    (
                        res,
                        elapsed_ms,
                        parsed_diff_files,
                        parsed_visual_preview,
                        ranges,
                        tree,
                        grid,
                    )
                })
                .await;

            let _ =
                this.update_in(cx, |workspace, window, cx| {
                    if workspace.exec_generation != generation {
                        return;
                    }
                    workspace.is_running = false;
                    let (
                        res,
                        elapsed_ms,
                        parsed_diff_files,
                        parsed_visual_preview,
                        ranges,
                        tree,
                        grid,
                    ) = result;
                    workspace.json_tree = tree;
                    workspace.data_grid = grid;
                    workspace.change_ranges = ranges;

                    match res {
                        Ok(output) => {
                            workspace.last_duration_ms = Some(elapsed_ms);
                            workspace.last_error = None;
                            workspace.encoded_output = export_bytes(output.binary);
                            workspace.visual_preview = parsed_visual_preview;

                            if supports_native_diff {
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

                            if supports_range_highlights {
                                let ranges = extract_regex_ranges(output.structured.as_ref());
                                workspace.apply_regex_highlights(ranges, cx);
                            } else {
                                workspace.clear_regex_highlights(cx);
                            }

                            replace_editor_text(&workspace.output_editor, output.text, window, cx);
                            workspace.record_execution_history(
                                exec_tool_id,
                                &recorded_options,
                                elapsed_ms,
                            );
                        }
                        Err(err) if err.is_cancelled() => {}
                        Err(err) => {
                            workspace.last_duration_ms = None;
                            workspace.last_error = Some(err.to_string());
                            workspace.last_diff_stats = None;
                            workspace.visual_preview = None;
                            if supports_native_diff {
                                workspace.diff_state.update(cx, |ds, cx| {
                                    ds.set_files(Vec::new(), cx);
                                });
                            }
                            if supports_range_highlights {
                                workspace.clear_regex_highlights(cx);
                            }
                        }
                    }
                    cx.notify();
                });
        }));
    }

    pub(crate) fn navigate_match(
        &self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = |ranges: &[Range<usize>], selected: Range<usize>| {
            if ranges.is_empty() {
                return None;
            }
            if forward {
                Some(
                    ranges
                        .iter()
                        .position(|r| r.start >= selected.end)
                        .unwrap_or(0),
                )
            } else {
                Some(
                    ranges
                        .iter()
                        .rposition(|r| r.end <= selected.start)
                        .unwrap_or(ranges.len() - 1),
                )
            }
        };
        if self.change_ranges.is_empty() {
            let matches = self.regex_decorations.get_ranges(cx);
            self.primary_input.update(cx, |editor, cx| {
                if let Some(index) = target(&matches, editor.selected_range()) {
                    editor.set_selected_range(matches[index].clone(), cx);
                    editor.focus(window, cx);
                }
            });
            return;
        }
        let selected = self.output_editor.read(cx).selected_range();
        let reports: Vec<_> = self
            .change_ranges
            .iter()
            .map(|change| change.report.clone())
            .collect();
        let Some(index) = target(&reports, selected) else {
            return;
        };
        let change = &self.change_ranges[index];
        if let Some(sources) = &change.sources {
            for (input, range) in [&self.primary_input, &self.secondary_input]
                .into_iter()
                .zip(sources)
            {
                input.update(cx, |editor, cx| {
                    if range.end <= editor.text().len() {
                        editor.set_selected_range(range.clone(), cx);
                    }
                });
            }
        }
        self.output_editor.update(cx, |editor, cx| {
            editor.set_selected_range(change.report.clone(), cx);
            editor.focus(window, cx);
        });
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

    /// Records a sanitized single-tool execution into `execution_history` (secrets & defaults stripped).
    pub(crate) fn record_execution_history(
        &mut self,
        tool_id: &str,
        options: &ToolOptions,
        elapsed_ms: f64,
    ) {
        let Some(tool) = self.registry.get(tool_id) else {
            return;
        };
        let schema = tool.options_schema();
        let safe = options.without_secrets(&schema);
        let defaults = ToolOptions::from_defaults(&schema).without_secrets(&schema);
        let mut compact = BTreeMap::new();
        for (k, v) in safe.iter() {
            if schema.iter().any(|s| s.key == k && !s.secret) && defaults.get(k) != Some(v) {
                let json_val = match v {
                    OptionValue::Bool(b) => serde_json::Value::Bool(*b),
                    OptionValue::Int(i) => serde_json::Value::from(*i),
                    OptionValue::Text(t) => serde_json::Value::String(t.clone()),
                };
                compact.insert((*k).to_owned(), json_val);
            }
        }
        let duration_ms = if elapsed_ms.is_finite() && elapsed_ms >= 0.0 {
            elapsed_ms.round() as u64
        } else {
            0
        };
        let timestamp_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if let Some(head) = self.execution_history.first_mut() {
            if head.tool_id == tool.id() && head.options == compact {
                head.duration_ms = duration_ms;
                head.timestamp_secs = timestamp_secs;
                self.persist_config();
                return;
            }
        }
        self.execution_history.insert(
            0,
            ExecutionHistoryEntry {
                tool_id: tool.id().to_owned(),
                options: compact,
                duration_ms,
                timestamp_secs,
            },
        );
        self.execution_history.truncate(MAX_EXECUTION_HISTORY);
        self.persist_config();
    }

    /// Switches to the recorded tool, restores its sanitized non-default options on top of defaults,
    /// and executes immediately.
    pub fn replay_history_entry(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.execution_history.get(index).cloned() else {
            return;
        };
        let Some(tool) = self.registry.get(&entry.tool_id) else {
            return;
        };
        let tool_id = tool.id();
        let schema = tool.options_schema();
        self.select_tool(tool_id, false, window, cx);
        let mut restored = ToolOptions::from_defaults(&schema);
        for (k, v) in &entry.options {
            if let Some(spec) = schema.iter().find(|s| s.key == k && !s.secret) {
                if let Ok(parsed) = spec.parse_json(v) {
                    restored.insert(spec.key, parsed);
                }
            }
        }
        self.option_values.insert(tool_id, restored.clone());
        self.record_saved_tool_options(tool_id, &restored);
        self.rebuild_option_inputs(window, cx);
        self.sync_editor_highlighters(cx);
        self.persist_config();
        self.trigger_execute_immediate(window, cx);
    }

    /// Appends a sanitized history entry as a new step in the Visual Pipeline Composer and switches to it.
    pub fn add_history_entry_to_pipeline(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.execution_history.get(index).cloned() else {
            return;
        };
        let Some(tool) = self.registry.get(&entry.tool_id) else {
            return;
        };
        let tool_id = tool.id();
        let schema = tool.options_schema();
        let mut arg_pairs = Vec::new();
        for (k, v) in &entry.options {
            if let Some(spec) = schema.iter().find(|s| s.key == k && !s.secret) {
                if let Ok(parsed) = spec.parse_json(v) {
                    let text = match parsed {
                        OptionValue::Bool(b) => b.to_string(),
                        OptionValue::Int(i) => i.to_string(),
                        OptionValue::Text(t) => t,
                    };
                    arg_pairs.push(format_step_arg_pair(k, &text));
                }
            }
        }
        let sanitized_args = arg_pairs.join(" ");
        self.select_tool(PIPELINE_TARGET_ID, false, window, cx);
        self.pipeline_add_step_with_args(tool_id, sanitized_args, window, cx);
    }

    /// Clears all persisted execution history entries.
    pub fn clear_execution_history(&mut self, cx: &mut Context<Self>) {
        if !self.execution_history.is_empty() {
            self.execution_history.clear();
            self.persist_config();
            cx.notify();
        }
    }
}

fn export_bytes(binary: Option<ferkit_core::BinaryOutput>) -> Option<std::sync::Arc<Vec<u8>>> {
    binary
        .filter(|b| b.mime != "image/svg+xml")
        .map(|b| std::sync::Arc::new(b.bytes))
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
