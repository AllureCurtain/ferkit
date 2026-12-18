//! File open/save dialogs, clipboard integration, buffer clearing/swapping,
//! and zero-polling event-driven global hotkey wakeups.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use ferkit_core::{OptionKind, OptionValue, SmartDetector, Tool, ToolOptions};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui_kit::*;

use crate::i18n::Locale;
use crate::theme::format_bytes;
use crate::views::preview::extract_exportable_binary;
use crate::views::ToolViewLayout;
use crate::workspace::options::default_options_for_tool;
use crate::workspace::FerKitWorkspace;

/// Reversible single-option mode/direction pairs used by the toolbar's `Swap & Flip` button.
fn inverted_mode_value(value: &str) -> Option<&'static str> {
    match value {
        "encode" => Some("decode"),
        "decode" => Some("encode"),
        "encrypt" => Some("decrypt"),
        "decrypt" => Some("encrypt"),
        "escape" => Some("unescape"),
        "unescape" => Some("escape"),
        "defang" => Some("fang"),
        "fang" => Some("defang"),
        "run-to-compose" => Some("compose-to-run"),
        "compose-to-run" => Some("run-to-compose"),
        "pem-to-jwk" | "pem-to-jwks" => Some("jwk-to-pem"),
        "jwk-to-pem" => Some("pem-to-jwk"),
        "to-binary" => Some("from-binary"),
        "from-binary" => Some("to-binary"),
        "to-decimal" => Some("from-decimal"),
        "from-decimal" => Some("to-decimal"),
        "morse-encode" => Some("morse-decode"),
        "morse-decode" => Some("morse-encode"),
        "nato-encode" => Some("nato-decode"),
        "nato-decode" => Some("nato-encode"),
        "punycode-encode" => Some("punycode-decode"),
        "punycode-decode" => Some("punycode-encode"),
        "qp-encode" => Some("qp-decode"),
        "qp-decode" => Some("qp-encode"),
        "mime-header-encode-b" | "mime-header-encode-q" => Some("mime-header-decode"),
        "mime-header-decode" => Some("mime-header-encode-b"),
        "xor-encrypt-hex" => Some("xor-decrypt-hex"),
        "xor-decrypt-hex" => Some("xor-encrypt-hex"),
        "json-to-binary" => Some("binary-to-json"),
        "binary-to-json" => Some("json-to-binary"),
        "pretty" => Some("minify"),
        "minify" => Some("pretty"),
        _ => None,
    }
}

/// Returns `true` if `Swap & Flip` can invert a directional option on `tool` in its current state.
pub(crate) fn can_flip_tool_options(tool: &dyn Tool, options: &ToolOptions) -> bool {
    let schema = tool.options_schema();
    for spec in &schema {
        if matches!(spec.key, "mode" | "direction") {
            if let OptionKind::Select { choices } = &spec.kind {
                let current = options.get_str(spec.key, spec.default.as_str().unwrap_or(""));
                if let Some(flipped) = inverted_mode_value(current) {
                    if choices.contains(&flipped) {
                        return true;
                    }
                }
            }
        }
    }

    // Check reversible `from` / `to` converter options (e.g., data-convert, env-convert, table-convert)
    let from_spec = schema.iter().find(|s| s.key == "from");
    let to_spec = schema.iter().find(|s| s.key == "to");
    if let (Some(fs), Some(ts)) = (from_spec, to_spec) {
        if let (
            OptionKind::Select {
                choices: from_choices,
            },
            OptionKind::Select {
                choices: to_choices,
            },
        ) = (&fs.kind, &ts.kind)
        {
            let cur_from = options.get_str("from", fs.default.as_str().unwrap_or("auto"));
            let cur_to = options.get_str("to", ts.default.as_str().unwrap_or("json"));
            if cur_from != "auto"
                && cur_from != cur_to
                && from_choices.contains(&cur_to)
                && to_choices.contains(&cur_from)
            {
                return true;
            }
        }
    }
    false
}

/// Attempts to flip directional options in place; returns `true` if any option changed.
fn flip_tool_options(tool: &dyn Tool, options: &mut ToolOptions) -> bool {
    let schema = tool.options_schema();
    for spec in &schema {
        if matches!(spec.key, "mode" | "direction") {
            if let OptionKind::Select { choices } = &spec.kind {
                let current = options
                    .get_str(spec.key, spec.default.as_str().unwrap_or(""))
                    .to_owned();
                if let Some(flipped) = inverted_mode_value(&current) {
                    if choices.contains(&flipped) {
                        options.insert(spec.key, OptionValue::Text(flipped.to_owned()));
                        return true;
                    }
                }
            }
        }
    }

    let from_spec = schema.iter().find(|s| s.key == "from");
    let to_spec = schema.iter().find(|s| s.key == "to");
    if let (Some(fs), Some(ts)) = (from_spec, to_spec) {
        if let (
            OptionKind::Select {
                choices: from_choices,
            },
            OptionKind::Select {
                choices: to_choices,
            },
        ) = (&fs.kind, &ts.kind)
        {
            let cur_from = options
                .get_str("from", fs.default.as_str().unwrap_or("auto"))
                .to_owned();
            let cur_to = options
                .get_str("to", ts.default.as_str().unwrap_or("json"))
                .to_owned();
            if cur_from != "auto"
                && cur_from != cur_to
                && from_choices.contains(&cur_to.as_str())
                && to_choices.contains(&cur_from.as_str())
            {
                options.insert("from", OptionValue::Text(cur_to));
                options.insert("to", OptionValue::Text(cur_from));
                return true;
            }
        }
    }
    false
}

fn is_probably_binary_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "webp"
            | "gif"
            | "bmp"
            | "ico"
            | "tif"
            | "tiff"
            | "pdf"
            | "zip"
            | "gz"
            | "zst"
            | "br"
            | "tar"
            | "wasm"
            | "bin"
            | "exe"
            | "dylib"
            | "so"
            | "dll"
            | "woff"
            | "woff2"
            | "ttf"
            | "otf"
            | "mp3"
            | "mp4"
    )
}

enum LoadedFile {
    Utf8(String),
    Binary { path: PathBuf, bytes_len: usize },
}

fn read_local_file_auto(path: PathBuf) -> std::io::Result<LoadedFile> {
    let meta = std::fs::metadata(&path)?;
    let bytes_len = meta.len() as usize;
    // Large files (>16 MiB) or known binary extensions stream directly via `ToolInput::File`.
    if bytes_len > 16 * 1024 * 1024 || is_probably_binary_extension(&path) {
        return Ok(LoadedFile::Binary { path, bytes_len });
    }
    let raw = std::fs::read(&path)?;
    if raw.contains(&0) {
        return Ok(LoadedFile::Binary {
            path,
            bytes_len: raw.len(),
        });
    }
    match String::from_utf8(raw) {
        Ok(text) => Ok(LoadedFile::Utf8(text)),
        Err(err) => Ok(LoadedFile::Binary {
            path,
            bytes_len: err.into_bytes().len(),
        }),
    }
}

pub(crate) fn format_binary_placeholder(locale: Locale, path: &Path, bytes_len: usize) -> String {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("binary-file");
    let size = format_bytes(bytes_len);
    let display = path.display().to_string();
    locale.binary_placeholder(name, &size, &display)
}

/// Zero-polling async signal driven directly by `GlobalHotKeyEvent::set_event_handler`.
pub(crate) struct HotkeySignal {
    pending: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl HotkeySignal {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            pending: AtomicBool::new(false),
            waker: Mutex::new(None),
        })
    }

    pub(crate) fn trigger(&self) {
        self.pending.store(true, Ordering::Release);
        if let Ok(mut guard) = self.waker.lock() {
            if let Some(waker) = guard.take() {
                waker.wake();
            }
        }
    }

    pub(crate) fn wait(self: &Arc<Self>) -> HotkeyWaitFuture {
        HotkeyWaitFuture {
            signal: Arc::clone(self),
        }
    }
}

pub(crate) struct HotkeyWaitFuture {
    signal: Arc<HotkeySignal>,
}

impl Future for HotkeyWaitFuture {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<()> {
        if self.signal.pending.swap(false, Ordering::AcqRel) {
            return Poll::Ready(());
        }
        if let Ok(mut guard) = self.signal.waker.lock() {
            *guard = Some(cx.waker().clone());
        }
        // Re-check after registering the waker so a trigger racing with poll cannot be lost.
        if self.signal.pending.swap(false, Ordering::AcqRel) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

/// Registers the default `Alt+Space` global hotkey and wires an event-driven signal.
pub(crate) fn register_event_driven_hotkey(
) -> (Option<GlobalHotKeyManager>, Option<Arc<HotkeySignal>>) {
    let Some(manager) = GlobalHotKeyManager::new().ok() else {
        return (None, None);
    };
    let hotkey = HotKey::new(Some(Modifiers::ALT), Code::Space);
    let registered_id = hotkey.id();
    if manager.register(hotkey).is_err() {
        return (Some(manager), None);
    }

    let signal = HotkeySignal::new();
    let signal_clone = Arc::clone(&signal);
    GlobalHotKeyEvent::set_event_handler(Some(move |ev: GlobalHotKeyEvent| {
        if ev.id == registered_id && ev.state == HotKeyState::Pressed {
            signal_clone.trigger();
        }
    }));

    (Some(manager), Some(signal))
}

/// Resolves the bytes and default extension for saving `output_text`.
/// When `output_text` is a `data:image/*;base64,...` URI (e.g., QR PNG or stripped image),
/// returns the decoded binary payload and real image extension unless `target_path` explicitly asks for `.txt`.
pub(crate) fn resolve_export_payload(
    output_text: &str,
    fallback_ext: &'static str,
    target_path: Option<&Path>,
) -> (Vec<u8>, &'static str) {
    let wants_raw_text = target_path
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"));
    if !wants_raw_text {
        if let Some(bin) = extract_exportable_binary(output_text) {
            return (bin.bytes, bin.extension);
        }
    }
    (output_text.as_bytes().to_vec(), fallback_ext)
}

impl FerKitWorkspace {
    pub fn clear_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_token.cancel();
        self.exec_generation = self.exec_generation.wrapping_add(1);
        self.is_running = false;

        self.pending_binary_file = None;
        self.suppress_editor_autorun = true;
        self.primary_input.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        if self.active_layout().is_two_pane() {
            self.secondary_input.update(cx, |state, cx| {
                state.set_value("", window, cx);
            });
            self.diff_state.update(cx, |ds, cx| {
                ds.set_files(Vec::new(), cx);
            });
        }
        if self.active_layout() == ToolViewLayout::PipelineCanvas {
            self.pipeline_traces.clear();
            self.pipeline_final_output.clear();
            self.pipeline_selected_step = None;
        }
        self.output_editor.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        self.suppress_editor_autorun = false;

        self.clear_regex_highlights(cx);
        self.visual_preview = None;
        self.last_error = None;
        self.last_diff_stats = None;
        self.last_duration_ms = None;
        cx.notify();
    }

    pub fn swap_io(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let layout = self.active_layout();
        if layout.is_two_pane() {
            let left_str = self.primary_input.read(cx).text().to_string();
            let right_str = self.secondary_input.read(cx).text().to_string();
            self.pending_binary_file = None;
            self.suppress_editor_autorun = true;
            self.primary_input.update(cx, |state, cx| {
                state.set_value(right_str, window, cx);
            });
            self.secondary_input.update(cx, |state, cx| {
                state.set_value(left_str, window, cx);
            });
            self.suppress_editor_autorun = false;
            if self.auto_run {
                self.trigger_execute_immediate(window, cx);
            } else {
                cx.notify();
            }
            return;
        }

        if layout != ToolViewLayout::DualPaneTransform {
            return;
        }
        let out_rope = self.output_editor.read(cx).text().clone();
        if out_rope.len() == 0 {
            return;
        }

        self.pending_binary_file = None;
        if let Some(tool) = self.registry.get(self.active_tool_id) {
            if let Some(inv_id) = tool.inverse_tool_id() {
                if self.registry.get(inv_id).is_some() {
                    self.active_tool_id = inv_id;
                    if let Some(tab) = self
                        .tabs
                        .iter_mut()
                        .find(|t| t.tab_id == self.active_tab_id)
                    {
                        tab.target_id = inv_id;
                    }
                    self.clear_regex_highlights(cx);
                    self.record_recent_tool(inv_id);
                    self.rebuild_option_inputs(window, cx);
                    self.sync_editor_highlighters(cx);
                    self.persist_config();
                }
            } else {
                let opts = self
                    .option_values
                    .entry(self.active_tool_id)
                    .or_insert_with(|| default_options_for_tool(tool.as_ref()));
                if flip_tool_options(tool.as_ref(), opts) {
                    self.rebuild_option_inputs(window, cx);
                    self.sync_editor_highlighters(cx);
                }
            }
        }

        self.suppress_editor_autorun = true;
        self.primary_input.update(cx, |state, cx| {
            state.set_value(out_rope.to_string(), window, cx);
        });
        self.suppress_editor_autorun = false;

        if self.auto_run {
            self.trigger_execute_immediate(window, cx);
        } else {
            cx.notify();
        }
    }

    pub fn copy_output(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.options.enable_clipboard {
            return;
        }
        let out_rope = self.output_editor.read(cx).text();
        if out_rope.len() > 0 {
            let text = out_rope.to_string();
            if let Ok(mut cb) = arboard::Clipboard::new() {
                if cb.set_text(text).is_ok() {
                    self.copied_feedback = true;
                    cx.notify();
                }
            }
        }
    }

    pub fn refresh_clipboard(
        &mut self,
        apply_immediately: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.options.enable_clipboard {
            return;
        }
        let text = arboard::Clipboard::new()
            .ok()
            .and_then(|mut cb| cb.get_text().ok());
        self.clipboard_match = text
            .as_deref()
            .and_then(|t| SmartDetector::detect_best(&self.registry, t));
        self.clipboard_banner_visible = self.clipboard_match.is_some();

        if apply_immediately && self.clipboard_match.is_some() {
            self.apply_clipboard_match(window, cx);
        } else {
            cx.notify();
        }
    }

    pub fn apply_clipboard_match(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.options.enable_clipboard {
            return;
        }
        let Some(matched_id) = self.clipboard_match.as_ref().map(|m| m.tool_id) else {
            return;
        };
        let Some(text) = arboard::Clipboard::new()
            .ok()
            .and_then(|mut cb| cb.get_text().ok())
        else {
            return;
        };

        self.clipboard_banner_visible = false;
        if self.active_tool_id != matched_id {
            self.active_tool_id = matched_id;
            if let Some(tab) = self
                .tabs
                .iter_mut()
                .find(|t| t.tab_id == self.active_tab_id)
            {
                tab.target_id = matched_id;
            }
            self.last_error = None;
            self.last_diff_stats = None;
            self.copied_feedback = false;
            self.clear_regex_highlights(cx);
            self.record_recent_tool(matched_id);
            self.rebuild_option_inputs(window, cx);
            self.sync_editor_highlighters(cx);
            self.persist_config();
        }

        self.pending_binary_file = None;
        self.suppress_editor_autorun = true;
        self.primary_input.update(cx, |state, cx| {
            state.set_value(text, window, cx);
        });
        self.suppress_editor_autorun = false;
        self.trigger_execute_immediate(window, cx);
    }

    /// Loads a local file into the active tab, seamlessly detecting binary vs UTF-8 content.
    pub fn load_file_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self._io_task = Some(cx.spawn_in(window, async move |this, cx| {
            let bg = cx.background_executor().clone();
            let loaded = bg.spawn(async move { read_local_file_auto(path) }).await;

            let _ = this.update_in(cx, |workspace, window, cx| match loaded {
                Ok(LoadedFile::Utf8(text)) => {
                    workspace.pending_binary_file = None;
                    workspace.last_error = None;
                    workspace.suppress_editor_autorun = true;
                    workspace.primary_input.update(cx, |state, cx| {
                        state.set_value(text, window, cx);
                    });
                    workspace.suppress_editor_autorun = false;
                    if workspace.auto_run {
                        workspace.trigger_execute_immediate(window, cx);
                    } else {
                        cx.notify();
                    }
                }
                Ok(LoadedFile::Binary { path, bytes_len }) => {
                    let placeholder = format_binary_placeholder(workspace.locale, &path, bytes_len);
                    workspace.pending_binary_file = Some(path);
                    workspace.last_error = None;
                    workspace.suppress_editor_autorun = true;
                    workspace.primary_input.update(cx, |state, cx| {
                        state.set_value(placeholder, window, cx);
                    });
                    workspace.suppress_editor_autorun = false;
                    if workspace.auto_run {
                        workspace.trigger_execute_immediate(window, cx);
                    } else {
                        cx.notify();
                    }
                }
                Err(err) => {
                    workspace.last_error = Some(format!("Failed to read file: {err}"));
                    cx.notify();
                }
            });
        }));
    }

    /// Handles external file drag-and-drop (`ExternalPaths`). Dropping two UTF-8 files onto
    /// a two-pane compare/diff tool populates both Left and Right panes simultaneously.
    pub fn handle_external_paths_drop(
        &mut self,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let files: Vec<PathBuf> = paths.iter().filter(|p| p.is_file()).cloned().collect();
        if files.is_empty() {
            return;
        }
        if self.active_layout().is_two_pane() && files.len() >= 2 {
            let left_path = files[0].clone();
            let right_path = files[1].clone();
            self._io_task = Some(cx.spawn_in(window, async move |this, cx| {
                let bg = cx.background_executor().clone();
                let loaded = bg
                    .spawn(async move {
                        let left = std::fs::read_to_string(&left_path)?;
                        let right = std::fs::read_to_string(&right_path)?;
                        Ok::<(String, String), std::io::Error>((left, right))
                    })
                    .await;
                let _ = this.update_in(cx, |workspace, window, cx| match loaded {
                    Ok((left, right)) => {
                        workspace.pending_binary_file = None;
                        workspace.last_error = None;
                        workspace.suppress_editor_autorun = true;
                        workspace.primary_input.update(cx, |state, cx| {
                            state.set_value(left, window, cx);
                        });
                        workspace.secondary_input.update(cx, |state, cx| {
                            state.set_value(right, window, cx);
                        });
                        workspace.suppress_editor_autorun = false;
                        if workspace.auto_run {
                            workspace.trigger_execute_immediate(window, cx);
                        } else {
                            cx.notify();
                        }
                    }
                    Err(err) => {
                        workspace.last_error = Some(format!("Failed to read dropped files: {err}"));
                        cx.notify();
                    }
                });
            }));
            return;
        }

        self.load_file_path(files[0].clone(), window, cx);
    }

    pub fn prompt_open_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open File in FerKit".into()),
        });

        self._io_task = Some(cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |workspace, window, cx| {
                workspace.load_file_path(path, window, cx);
            });
        }));
    }

    pub(crate) fn suggested_output_extension(&self) -> &'static str {
        let opts = self.option_values.get(self.active_tool_id);
        let (_, out_lang) = self.current_highlighter_pair();
        match self.active_tool_id {
            "qr-generate" => match opts.map(|o| o.get_str("render", "unicode")) {
                Some("svg") => "svg",
                Some("png-data-uri") => "png",
                _ => "txt",
            },
            "barcode-gen" => match opts.map(|o| o.get_str("format", "svg")) {
                Some("svg" | "svg-data-uri") => "svg",
                _ => "txt",
            },
            "svg-placeholder" => match opts.map(|o| o.get_str("format", "svg")) {
                Some("svg" | "data-uri") => "svg",
                Some("html-img") => "html",
                _ => "txt",
            },
            "image-inspect" => match opts.map(|o| o.get_str("mode", "inspect")) {
                Some("strip-to-png") => "png",
                Some("strip-to-jpeg") => "jpg",
                Some("strip-to-webp") => "webp",
                _ => "json",
            },
            "markdown-html" => match opts.map(|o| o.get_str("mode", "html")) {
                Some("html") => "html",
                Some("toc") => "md",
                _ => "txt",
            },
            "html-to-markdown" | "cheatsheet" => "md",
            "json-schema-gen" => match opts.map(|o| o.get_str("target", "rust-serde")) {
                Some("rust-serde") => "rs",
                Some("typescript") => "ts",
                Some("json-schema") => "json",
                _ => "txt",
            },
            "curl-parse" => match opts.map(|o| o.get_str("target", "json")) {
                Some("fetch") => "js",
                Some("reqwest") => "rs",
                Some("python-requests") => "py",
                _ => "json",
            },
            "data-convert" => match opts.map(|o| o.get_str("to", "json")) {
                Some("csv") => "csv",
                Some("yaml") => "yaml",
                Some("toml") => "toml",
                Some("xml") => "xml",
                Some("json") => "json",
                _ => "txt",
            },
            "table-convert" => match opts.map(|o| o.get_str("to", "markdown")) {
                Some("markdown") => "md",
                Some("html") => "html",
                Some("csv") => "csv",
                Some("tsv") => "tsv",
                Some("json") => "json",
                _ => "txt",
            },
            "env-convert" => match opts.map(|o| o.get_str("to", "json")) {
                Some("dotenv") => "env",
                Some("shell-export" | "docker-args") => "sh",
                Some("yaml") => "yaml",
                Some("toml") => "toml",
                Some("json") => "json",
                _ => "txt",
            },
            "code-format" => match opts.map(|o| o.get_str("language", "auto")) {
                Some("css") => "css",
                Some("html") => "html",
                Some("js") => "js",
                _ => "txt",
            },
            "docker-compose" => match opts.map(|o| o.get_str("mode", "auto")) {
                Some("compose-to-run") => "sh",
                _ => "yaml",
            },
            "list-convert" => match opts.map(|o| o.get_str("preset", "sql-in")) {
                Some("sql-in" | "sql-in-num") => "sql",
                Some("json-array") => "json",
                Some("csv") => "csv",
                Some("yaml-list") => "yaml",
                Some("rust-vec") => "rs",
                Some("python-list") => "py",
                Some("go-slice") => "go",
                _ => "txt",
            },
            "keygen" => match opts.map(|o| o.get_str("output", "bundle")) {
                Some("json") => "json",
                _ => "pem",
            },
            "pem-jwk" => match opts.map(|o| o.get_str("mode", "auto")) {
                Some("jwk-to-pem") => "pem",
                _ => "json",
            },
            "xml-format" => "xml",
            "sql-format" => "sql",
            "text-diff" => "patch",
            _ => match out_lang {
                "json" => "json",
                "yaml" => "yaml",
                "toml" => "toml",
                "rust" => "rs",
                "typescript" => "ts",
                "javascript" => "js",
                "python" => "py",
                "go" => "go",
                "css" => "css",
                "bash" => "sh",
                "html" => "html",
                "markdown" => "md",
                _ => "txt",
            },
        }
    }

    pub fn prompt_save_output(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let out_rope = self.output_editor.read(cx).text().clone();
        if out_rope.len() == 0 {
            return;
        }
        let default_dir = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let fallback_ext = self.suggested_output_extension();
        let ext = if out_rope.len() <= 32 * 1024 * 1024 {
            let preview_text = out_rope.to_string();
            extract_exportable_binary(&preview_text)
                .map(|b| b.extension)
                .unwrap_or(fallback_ext)
        } else {
            fallback_ext
        };
        let suggested = format!("ferkit-output.{ext}");
        let rx = cx.prompt_for_new_path(&default_dir, Some(&suggested));

        self._io_task = Some(cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else {
                return;
            };
            let bg = cx.background_executor().clone();
            // Convert Rope -> bytes (decoding `data:image/*;base64,...` to native binary unless `.txt`)
            // on the background worker thread so multi-megabyte exports never stall UI.
            let res = bg
                .spawn(async move {
                    let text = out_rope.to_string();
                    let (bytes, _) = resolve_export_payload(&text, fallback_ext, Some(&path));
                    std::fs::write(&path, bytes)
                })
                .await;

            let _ = this.update_in(cx, |workspace, _, cx| {
                match res {
                    Ok(()) => {
                        workspace.saved_feedback = true;
                        workspace.last_error = None;
                    }
                    Err(err) => {
                        workspace.last_error = Some(format!("Failed to save output: {err}"));
                    }
                }
                cx.notify();
            });
        }));
    }
}
