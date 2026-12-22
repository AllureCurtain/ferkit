//! File open/save dialogs, clipboard integration, buffer clearing/swapping,
//! and zero-polling event-driven global hotkey wakeups.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use ferkit_core::{SmartDetector, ToolOptions};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui_kit::*;

use crate::config::default_global_hotkey;
use crate::i18n::Locale;
use crate::theme::format_bytes;
use crate::views::preview::{extract_exportable_binary, sniff_data_uri_image_extension};
use crate::views::ToolViewLayout;
use crate::workspace::options::default_options_for_tool;
use crate::workspace::FerKitWorkspace;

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
    let mut modifiers = Modifiers::empty();
    let mut key_code: Option<Code> = None;

    for raw in combo.split('+') {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers |= Modifiers::CONTROL,
            "alt" | "option" | "opt" => modifiers |= Modifiers::ALT,
            "shift" => modifiers |= Modifiers::SHIFT,
            "super" | "cmd" | "command" | "meta" | "win" => modifiers |= Modifiers::META,
            "space" => key_code = Some(Code::Space),
            "k" => key_code = Some(Code::KeyK),
            "f" => key_code = Some(Code::KeyF),
            "j" => key_code = Some(Code::KeyJ),
            _ => return None,
        }
    }

    let code = key_code?;
    let mods = if modifiers.is_empty() {
        None
    } else {
        Some(modifiers)
    };
    Some(HotKey::new(mods, code))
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

/// Registers the requested global wakeup hotkey and wires a zero-polling event-driven signal.
pub(crate) fn register_event_driven_hotkey(
    combo: &str,
) -> (
    Option<GlobalHotKeyManager>,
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
        return (Some(manager), None, HotkeyStatus::Unavailable(normalized));
    }
    tracing::debug!(shortcut = %normalized, "registered global hotkey");

    let signal = HotkeySignal::new();
    let signal_clone = Arc::clone(&signal);
    GlobalHotKeyEvent::set_event_handler(Some(move |ev: GlobalHotKeyEvent| {
        if ev.id == registered_id && ev.state == HotKeyState::Pressed {
            signal_clone.trigger();
        }
    }));

    (
        Some(manager),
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
            match arboard::Clipboard::new() {
                Ok(mut cb) => match cb.set_text(text) {
                    Ok(()) => {
                        self.copied_feedback = true;
                        cx.notify();
                    }
                    Err(err) => {
                        tracing::warn!(?err, "failed to write output to system clipboard");
                    }
                },
                Err(err) => {
                    tracing::warn!(?err, "failed to open system clipboard for copy");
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
        let text = match arboard::Clipboard::new() {
            Ok(mut cb) => match cb.get_text() {
                Ok(t) => Some(t),
                Err(err) => {
                    tracing::debug!(?err, "clipboard did not contain plain text");
                    None
                }
            },
            Err(err) => {
                tracing::warn!(?err, "failed to open system clipboard for refresh");
                None
            }
        };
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
        let Some(text) = (match arboard::Clipboard::new() {
            Ok(mut cb) => match cb.get_text() {
                Ok(t) => Some(t),
                Err(err) => {
                    tracing::warn!(
                        ?err,
                        "failed to read clipboard text when applying detection"
                    );
                    None
                }
            },
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "failed to open system clipboard when applying detection"
                );
                None
            }
        }) else {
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
                    workspace.pending_binary_file = Some(AttachedBinaryFile { path, bytes_len });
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
                    tracing::warn!(?err, "failed to load input file");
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
                const MAX_TWO_PANE_BYTES: u64 = 16 * 1024 * 1024;
                let bg = cx.background_executor().clone();
                let loaded = bg
                    .spawn(async move {
                        let left_len = std::fs::metadata(&left_path)?.len();
                        let right_len = std::fs::metadata(&right_path)?.len();
                        if left_len > MAX_TWO_PANE_BYTES || right_len > MAX_TWO_PANE_BYTES {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::InvalidInput,
                                "two-pane drag-and-drop is limited to UTF-8 files <= 16 MiB each",
                            ));
                        }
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
                        tracing::warn!(?err, "failed to read dropped files");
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
            prompt: Some(self.locale.open_file_dialog_title().into()),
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
        if out_rope.len() == 0 {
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
                        tracing::warn!(?err, "failed to save tool output to disk");
                        workspace.last_error = Some(format!("Failed to save output: {err}"));
                    }
                }
                cx.notify();
            });
        }));
    }
}
