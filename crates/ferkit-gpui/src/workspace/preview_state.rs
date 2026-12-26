use ferkit_core::{OptionKind, OptionValue};
use gpui_kit::*;

use super::options;
use super::state::{replace_editor_text, FerKitWorkspace};

impl FerKitWorkspace {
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
