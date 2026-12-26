//! File open/save dialogs, clipboard integration, buffer clearing/swapping,
//! and zero-polling event-driven global hotkey wakeups.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use ferkit_core::{
    CancellationToken, SmartDetector, ToolError, ToolInput, ToolOptions, ToolResult,
};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui_kit::*;
use std::io::Read;

use crate::config::default_global_hotkey;
use crate::i18n::Locale;
use crate::theme::format_bytes;
use crate::views::preview::{extract_exportable_binary, sniff_data_uri_image_extension};
use crate::views::ToolViewLayout;
use crate::workspace::options::default_options_for_tool;
use crate::workspace::{replace_editor_text, FerKitWorkspace};

/// Attached binary file metadata cached off the UI thread so rendering and locale updates
/// never invoke synchronous `std::fs::metadata` on GPUI's main thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachedBinaryFile {
    pub path: PathBuf,
    pub bytes_len: usize,
}

/// Live registration status for the system-wide wakeup hotkey displayed in Settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyStatus {
    Active(String),
    Disabled,
    Unavailable(String),
}

/// Parses a human-readable hotkey combo like `"Ctrl+Alt+Space"` or `"Alt+Space"` into a `HotKey`.
pub(crate) fn parse_hotkey_combo(combo: &str) -> Option<HotKey> {
    let mut parts: Vec<&str> = combo.split('+').map(str::trim).collect();
    for key in &mut parts {
        if key.eq_ignore_ascii_case("opt") {
            *key = "Alt";
        } else if key.eq_ignore_ascii_case("win")
            || key.eq_ignore_ascii_case("cmd")
            || key.eq_ignore_ascii_case("command")
            || key.eq_ignore_ascii_case("meta")
        {
            *key = "Super";
        }
    }
    let parsed = parts.join("+").parse::<HotKey>().ok()?;
    (!parsed.mods.is_empty()).then_some(parsed)
}

pub(crate) fn is_probably_binary_extension(path: &Path) -> bool {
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
            | "avif"
            | "docx"
            | "pptx"
            | "xlsx"
            | "xls"
            | "ods"
            | "parquet"
            | "pdf"
            | "zip"
            | "gz"
            | "tgz"
            | "7z"
            | "xz"
            | "bz2"
            | "zst"
            | "br"
            | "tar"
            | "sqlite"
            | "db"
            | "der"
            | "p12"
            | "pfx"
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

struct LoadedFile {
    text: String,
    attachment: Option<AttachedBinaryFile>,
}

fn load_file(
    path: PathBuf,
    locale: Locale,
    tool: &str,
    accepts_directory: bool,
) -> std::io::Result<LoadedFile> {
    if accepts_directory && path.is_dir() {
        return Ok(LoadedFile {
            text: path.display().to_string(),
            attachment: Some(AttachedBinaryFile { path, bytes_len: 0 }),
        });
    }
    let file = std::fs::File::open(&path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            locale.ui("file_error"),
        ));
    }
    let bytes_len = metadata.len() as usize;
    let large = bytes_len > 16 * 1024 * 1024;
    let mut raw = Vec::new();
    if tool != "file-type" && !is_probably_binary_extension(&path) {
        let limit = if large {
            16 * 1024
        } else {
            16 * 1024 * 1024 + 1
        };
        file.take(limit).read_to_end(&mut raw)?;
        if !large && raw.len() <= 16 * 1024 * 1024 && !raw.contains(&0) {
            if let Ok(text) = String::from_utf8(std::mem::take(&mut raw)) {
                return Ok(LoadedFile {
                    text,
                    attachment: None,
                });
            }
        }
    }
    let text = if !raw.is_empty() && !raw.contains(&0) {
        format!(
            "{} · {} · {}\n{}",
            locale.ui("file_preview"),
            path.display(),
            format_bytes(bytes_len),
            String::from_utf8_lossy(&raw)
        )
    } else {
        format_binary_placeholder(locale, &path, bytes_len)
    };
    Ok(LoadedFile {
        text,
        attachment: Some(AttachedBinaryFile { path, bytes_len }),
    })
}

/// File previews are never passed to two-pane tools. Load the complete text on the worker.
pub(super) fn resolve_pair(
    input: ToolInput,
    files: (Option<AttachedBinaryFile>, Option<AttachedBinaryFile>),
    binary: bool,
    token: &CancellationToken,
) -> ToolResult<ToolInput> {
    if files.0.is_none() && files.1.is_none() {
        return Ok(input);
    }
    let ToolInput::RopePair { left, right } = input else {
        return Ok(input);
    };
    if binary {
        use ferkit_core::BinarySource;
        let side =
            |file: Option<AttachedBinaryFile>, rope: gpui_kit::component::input::Rope| match file {
                Some(f) => Ok(BinarySource::File(f.path)),
                None => BinarySource::from_inline(&rope.to_string()),
            };
        return Ok(ToolInput::BinaryPair {
            left: side(files.0, left)?,
            right: side(files.1, right)?,
        });
    }
    let read = |file: Option<AttachedBinaryFile>,
                rope: gpui_kit::component::input::Rope|
     -> ToolResult<String> {
        token.check()?;
        let Some(file) = file else {
            return Ok(rope.to_string());
        };
        let mut data = Vec::new();
        ToolInput::from_file(file.path).for_each_chunk(|chunk| {
            token.check()?;
            if chunk.contains(&0) {
                return Err(ToolError::InvalidInput("Expected UTF-8 text".into()));
            }
            data.try_reserve(chunk.len())
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            data.extend_from_slice(chunk);
            Ok(())
        })?;
        String::from_utf8(data).map_err(|e| ToolError::InvalidInput(e.to_string()))
    };
    Ok(ToolInput::from_pair(
        read(files.0, left)?,
        read(files.1, right)?,
    ))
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

pub(crate) fn format_multi_file_placeholder(
    locale: Locale,
    files: &[AttachedBinaryFile],
) -> String {
    let total_bytes: usize = files.iter().map(|f| f.bytes_len).sum();
    let mut out = format!(
        "{} ({} · {})\n",
        locale.ui("attached_files"),
        files.len(),
        format_bytes(total_bytes)
    );
    for (idx, file) in files.iter().enumerate() {
        let name = file
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file");
        out.push_str(&format!(
            "{}. {} ({})\n",
            idx + 1,
            name,
            format_bytes(file.bytes_len)
        ));
    }
    out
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

pub(crate) struct RegisteredHotkey(GlobalHotKeyManager, HotKey);

impl Drop for RegisteredHotkey {
    fn drop(&mut self) {
        let _ = self.0.unregister(self.1);
    }
}

// The platform crate accepts only one process-wide handler. Route it to the latest registration.
fn route_hotkey(id: u32, signal: &Arc<HotkeySignal>) {
    static ACTIVE: Mutex<Option<(u32, std::sync::Weak<HotkeySignal>)>> = Mutex::new(None);
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        GlobalHotKeyEvent::set_event_handler(Some(|ev: GlobalHotKeyEvent| {
            if ev.state != HotKeyState::Pressed {
                return;
            }
            let active = ACTIVE
                .lock()
                .expect("global hotkey active slot mutex poisoned")
                .clone();
            if let Some((_, signal)) = active.filter(|(id, _)| *id == ev.id) {
                if let Some(signal) = signal.upgrade() {
                    signal.trigger();
                }
            }
        }));
    });
    *ACTIVE
        .lock()
        .expect("global hotkey active slot mutex poisoned") = Some((id, Arc::downgrade(signal)));
}

/// Registers the requested global wakeup hotkey and wires a zero-polling event-driven signal.
pub(crate) fn register_event_driven_hotkey(
    combo: &str,
) -> (
    Option<RegisteredHotkey>,
    Option<Arc<HotkeySignal>>,
    HotkeyStatus,
) {
    let normalized = if combo.trim().is_empty() {
        default_global_hotkey().to_owned()
    } else {
        combo.trim().to_owned()
    };
    let Some(hotkey) = parse_hotkey_combo(&normalized) else {
        tracing::warn!(shortcut = %normalized, "invalid global hotkey configuration");
        return (None, None, HotkeyStatus::Unavailable(normalized));
    };

    let manager = match GlobalHotKeyManager::new() {
        Ok(m) => m,
        Err(err) => {
            tracing::warn!(?err, "failed to initialize global hotkey manager");
            return (None, None, HotkeyStatus::Unavailable(normalized));
        }
    };
    let registered_id = hotkey.id();
    if let Err(err) = manager.register(hotkey) {
        tracing::warn!(
            ?err,
            shortcut = %normalized,
            "global hotkey registration failed (likely claimed by another application)"
        );
        return (None, None, HotkeyStatus::Unavailable(normalized));
    }
    tracing::debug!(shortcut = %normalized, "registered global hotkey");

    let signal = HotkeySignal::new();
    route_hotkey(registered_id, &signal);
    (
        Some(RegisteredHotkey(manager, hotkey)),
        Some(signal),
        HotkeyStatus::Active(normalized),
    )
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
        self.json_tree = None;
        self.data_grid = None;
        self.change_ranges.clear();
        self.encoded_output = None;
        self.cancel_token.cancel();
        self.exec_generation = self.exec_generation.wrapping_add(1);
        self.is_running = false;

        self.edit_revision = self.edit_revision.wrapping_add(1);
        self.dirty = false;
        if self.active_layout().is_two_pane() {
            self.right_file = None;
        }
        self.pending_binary_file = None;
        self.pending_multi_files.clear();
        self.dropped_file_suggestion = None;
        self.suppress_editor_autorun = true;
        replace_editor_text(&self.primary_input, "", window, cx);
        if self.active_layout().is_two_pane() {
            replace_editor_text(&self.secondary_input, "", window, cx);
            self.diff_state.update(cx, |ds, cx| {
                ds.set_files(Vec::new(), cx);
            });
        }
        if self.active_layout() == ToolViewLayout::PipelineCanvas {
            self.pipeline_traces.clear();
            self.pipeline_final_output.clear();
            self.pipeline_selected_step = None;
        }
        replace_editor_text(&self.output_editor, "", window, cx);
        self.suppress_editor_autorun = false;

        self.clear_regex_highlights(cx);
        self.visual_preview = None;
        self.last_error = None;
        self.last_diff_stats = None;
        self.last_duration_ms = None;
        self.remember_input(cx);
        if self.restore_inputs {
            self.persist_config();
        }
        cx.notify();
    }

    pub fn swap_io(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let layout = self.active_layout();
        if layout.is_two_pane() {
            let left_str = self.primary_input.read(cx).text().to_string();
            let right_str = self.secondary_input.read(cx).text().to_string();
            std::mem::swap(&mut self.pending_binary_file, &mut self.right_file);
            self.suppress_editor_autorun = true;
            replace_editor_text(&self.primary_input, right_str, window, cx);
            replace_editor_text(&self.secondary_input, left_str, window, cx);
            self.suppress_editor_autorun = false;
            self.inputs_changed(true, false, window, cx);
            return;
        }

        if layout != ToolViewLayout::DualPaneTransform {
            return;
        }
        let out_rope = self.output_editor.read(cx).text().clone();
        if self.is_running || out_rope.len() == 0 {
            return;
        }

        self.pending_binary_file = None;
        self.pending_multi_files.clear();
        self.dropped_file_suggestion = None;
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
                if tool.invert_options(opts) {
                    let inverted_snapshot = opts.clone();
                    self.record_saved_tool_options(self.active_tool_id, &inverted_snapshot);
                    self.rebuild_option_inputs(window, cx);
                    self.sync_editor_highlighters(cx);
                    self.persist_config();
                }
            }
        }

        self.suppress_editor_autorun = true;
        replace_editor_text(&self.primary_input, out_rope.to_string(), window, cx);
        self.suppress_editor_autorun = false;

        self.inputs_changed(true, false, window, cx);
    }

    pub fn copy_output(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.options.enable_clipboard {
            return;
        }
        let out_rope = self.output_editor.read(cx).text().clone();
        if out_rope.len() == 0 {
            return;
        }
        let generation = self.exec_generation;
        cx.spawn(async move |this, cx| {
            let copied = cx
                .background_executor()
                .spawn(async move {
                    let text = out_rope.to_string();
                    match arboard::Clipboard::new() {
                        Ok(mut cb) => match cb.set_text(text) {
                            Ok(()) => true,
                            Err(err) => {
                                tracing::warn!(?err, "failed to write output to system clipboard");
                                false
                            }
                        },
                        Err(err) => {
                            tracing::warn!(?err, "failed to open system clipboard for copy");
                            false
                        }
                    }
                })
                .await;
            if copied {
                let _ = this.update(cx, |ws, cx| {
                    if ws.exec_generation == generation {
                        ws.copied_feedback = true;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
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
        self.read_clipboard(apply_immediately, window, cx);
    }

    pub fn apply_clipboard_match(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.options.enable_clipboard && self.clipboard_match.is_some() {
            self.read_clipboard(true, window, cx);
        }
    }

    fn read_clipboard(&mut self, apply: bool, window: &mut Window, cx: &mut Context<Self>) {
        let registry = self.registry.clone();
        let revision = self.edit_revision;
        self._clipboard_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let text = arboard::Clipboard::new().ok()?.get_text().ok()?;
                    let detected = SmartDetector::detect_best(&registry, &text)?;
                    Some((detected, apply.then_some(text)))
                })
                .await;
            let _ = this.update_in(cx, |ws, window, cx| {
                if apply && ws.edit_revision != revision {
                    return;
                }
                ws.clipboard_match = None;
                ws.clipboard_banner_visible = false;
                if let Some((detected, text)) = result {
                    let id = detected.tool_id;
                    ws.clipboard_match = Some(detected);
                    if let Some(text) = text {
                        ws.use_clipboard(id, text, window, cx);
                    } else {
                        ws.clipboard_banner_visible = true;
                    }
                }
                cx.notify();
            });
        }));
    }

    fn use_clipboard(
        &mut self,
        matched_id: &'static str,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    /// Loads a local file into the active tab, seamlessly detecting binary vs UTF-8 content.
    #[cfg(test)]
    pub fn load_file_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.load_paths(vec![path], window, cx);
    }

    pub fn handle_external_paths_drop(
        &mut self,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !paths.is_empty() {
            self.load_paths(paths.to_vec(), window, cx);
        }
    }

    fn sync_multi_file_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending_multi_files.is_empty() {
            self.clear_input(window, cx);
            return;
        }
        let placeholder = format_multi_file_placeholder(self.locale, &self.pending_multi_files);
        self.suppress_editor_autorun = true;
        replace_editor_text(&self.primary_input, placeholder, window, cx);
        self.suppress_editor_autorun = false;
        self.inputs_changed(false, false, window, cx);
    }

    pub fn move_multi_file_up(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index == 0 || index >= self.pending_multi_files.len() {
            return;
        }
        self.pending_multi_files.swap(index - 1, index);
        self.sync_multi_file_placeholder(window, cx);
    }

    pub fn move_multi_file_down(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index + 1 >= self.pending_multi_files.len() {
            return;
        }
        self.pending_multi_files.swap(index, index + 1);
        self.sync_multi_file_placeholder(window, cx);
    }

    pub fn remove_multi_file(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.pending_multi_files.len() {
            return;
        }
        self.pending_multi_files.remove(index);
        self.sync_multi_file_placeholder(window, cx);
    }

    pub fn clear_multi_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending_multi_files.is_empty() {
            return;
        }
        self.pending_multi_files.clear();
        self.clear_input(window, cx);
    }

    pub fn apply_dropped_file_suggestion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((path, matched)) = self.dropped_file_suggestion.take() else {
            return;
        };
        self.pending_binary_file = None;
        self.select_tool(matched.tool_id, false, window, cx);
        self.load_paths(vec![path], window, cx);
    }

    pub fn dismiss_dropped_file_suggestion(&mut self, cx: &mut Context<Self>) {
        if self.dropped_file_suggestion.take().is_some() {
            cx.notify();
        }
    }

    fn load_paths(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        enum LoadOutcome {
            MultiFiles(Vec<AttachedBinaryFile>),
            Files {
                left: LoadedFile,
                right: Option<LoadedFile>,
                suggestion: Option<(PathBuf, ferkit_core::DetectionMatch)>,
            },
        }

        let revision = self.edit_revision;
        let tab = self.active_tab_id;
        let locale = self.locale;
        let tool = self.active_tool_id;
        let registry = self.registry.clone();
        let active_tool = self.registry.get(self.active_tool_id);
        let accepts_directory = active_tool.as_ref().is_some_and(|t| t.accepts_directory());
        let accepts_binary_input = active_tool
            .as_ref()
            .is_some_and(|t| t.accepts_binary_input());
        let accepts_multi_file_manifest = active_tool
            .as_ref()
            .is_some_and(|t| t.accepts_multi_file_manifest());
        let paired = self.active_layout().is_two_pane();
        self._io_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let should_attach_multi = accepts_multi_file_manifest
                        && (paths.len() > 1
                            || paths.iter().any(|p| {
                                p.extension().is_some_and(|s| s.eq_ignore_ascii_case("pdf"))
                            }));
                    if should_attach_multi {
                        let mut attached = Vec::with_capacity(paths.len());
                        for path in paths {
                            let metadata = std::fs::metadata(&path)?;
                            if !metadata.is_file() {
                                return Err(std::io::Error::new(
                                    std::io::ErrorKind::InvalidInput,
                                    locale.ui("file_error"),
                                ));
                            }
                            attached.push(AttachedBinaryFile {
                                path,
                                bytes_len: metadata.len() as usize,
                            });
                        }
                        return Ok(LoadOutcome::MultiFiles(attached));
                    }
                    let mut paths = paths.into_iter();
                    let path = paths
                        .next()
                        .ok_or_else(|| std::io::Error::other(locale.ui("file_error")))?;
                    let left = load_file(path, locale, tool, accepts_directory)?;
                    let right = paths
                        .next()
                        .filter(|_| paired)
                        .map(|p| load_file(p, locale, tool, accepts_directory))
                        .transpose()?;
                    let suggestion = if right.is_none() && !accepts_binary_input {
                        left.attachment.as_ref().and_then(|att| {
                            SmartDetector::detect_file_best(&registry, &att.path)
                                .ok()
                                .flatten()
                                .filter(|matched| matched.tool_id != tool)
                                .map(|matched| (att.path.clone(), matched))
                        })
                    } else {
                        None
                    };
                    Ok::<_, std::io::Error>(LoadOutcome::Files {
                        left,
                        right,
                        suggestion,
                    })
                })
                .await;
            let _ = this.update_in(cx, |ws, window, cx| {
                if ws.active_tab_id != tab || ws.edit_revision != revision {
                    return;
                }
                match result {
                    Ok(LoadOutcome::MultiFiles(files)) => {
                        ws.pending_binary_file = None;
                        ws.dropped_file_suggestion = None;
                        ws.pending_multi_files.extend(files);
                        ws.sync_multi_file_placeholder(window, cx);
                    }
                    Ok(LoadOutcome::Files {
                        left,
                        right,
                        suggestion,
                    }) => {
                        ws.pending_multi_files.clear();
                        ws.pending_binary_file = left.attachment;
                        ws.dropped_file_suggestion = suggestion;
                        ws.suppress_editor_autorun = true;
                        replace_editor_text(&ws.primary_input, left.text, window, cx);
                        if let Some(right) = right {
                            ws.right_file = right.attachment;
                            replace_editor_text(&ws.secondary_input, right.text, window, cx);
                        }
                        ws.suppress_editor_autorun = false;
                        ws.inputs_changed(false, false, window, cx);
                    }
                    Err(e) => {
                        ws.last_error = Some(format!("{} · {e}", ws.locale.ui("file_error")));
                        cx.notify();
                    }
                }
            });
        }));
    }

    pub fn prompt_open_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let revision = self.edit_revision;
        let active_tool = self.registry.get(self.active_tool_id);
        let accepts_directory = active_tool.as_ref().is_some_and(|t| t.accepts_directory());
        let accepts_multi_file_manifest = active_tool
            .as_ref()
            .is_some_and(|t| t.accepts_multi_file_manifest());
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: accepts_directory,
            multiple: self.active_layout().is_two_pane() || accepts_multi_file_manifest,
            prompt: Some(self.locale.open_file_dialog_title().into()),
        });

        self._io_task = Some(cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            if paths.is_empty() {
                return;
            }
            let _ = this.update_in(cx, |workspace, window, cx| {
                if workspace.edit_revision == revision {
                    workspace.load_paths(paths, window, cx);
                }
            });
        }));
    }

    pub(crate) fn suggested_output_extension(&self) -> &'static str {
        let Some(tool) = self.registry.get(self.active_tool_id) else {
            return "txt";
        };
        let default_opts;
        let opts = match self.option_values.get(self.active_tool_id) {
            Some(o) => o,
            None => {
                default_opts = ToolOptions::from_defaults(&tool.options_schema());
                &default_opts
            }
        };
        tool.output_extension(opts)
    }

    pub fn prompt_save_output(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let out_rope = self.output_editor.read(cx).text().clone();
        let binary = if self.active_tool_id == crate::theme::PIPELINE_TARGET_ID
            && self.pipeline_selected_step.is_some()
        {
            None
        } else {
            self.encoded_output.clone()
        };
        if self.is_running || (out_rope.len() == 0 && binary.is_none()) {
            return;
        }
        let default_dir = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let fallback_ext = self.suggested_output_extension();
        // Sniff `data:image/<mime>;base64,` from at most the first 96 bytes on the UI thread
        // so large base64 outputs never copy or decode on the main thread before opening the dialog.
        let mut prefix = String::with_capacity(96);
        for chunk in out_rope.chunks() {
            for ch in chunk.chars() {
                prefix.push(ch);
                if prefix.len() >= 96 {
                    break;
                }
            }
            if prefix.len() >= 96 {
                break;
            }
        }
        let ext = sniff_data_uri_image_extension(&prefix).unwrap_or(fallback_ext);
        let suggested = format!("ferkit-output.{ext}");
        let generation = self.exec_generation;
        let rx = cx.prompt_for_new_path(&default_dir, Some(&suggested));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else {
                return;
            };
            let bg = cx.background_executor().clone();
            // Convert Rope -> bytes (decoding `data:image/*;base64,...` to native binary unless `.txt`)
            // on the background worker thread so multi-megabyte exports never stall UI.
            let res = bg
                .spawn(async move {
                    let text_file = path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("txt"));
                    if let Some(bytes) = binary.filter(|_| !text_file || fallback_ext == "txt") {
                        return std::fs::write(&path, bytes.as_slice());
                    }
                    let text = out_rope.to_string();
                    let (bytes, _) = resolve_export_payload(&text, fallback_ext, Some(&path));
                    std::fs::write(&path, bytes)
                })
                .await;

            let _ = this.update_in(cx, |workspace, _, cx| {
                if workspace.exec_generation != generation {
                    return;
                }
                match res {
                    Ok(()) => {
                        workspace.saved_feedback = true;
                        workspace.last_error = None;
                    }
                    Err(err) => {
                        tracing::warn!(?err, "failed to save tool output to disk");
                        workspace.last_error =
                            Some(format!("{} · {err}", workspace.locale.ui("save_error")));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
