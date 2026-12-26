//! Persistent desktop user configuration (`~/.config/ferkit/state.json` or OS equivalent).

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use ferkit_core::{Pipeline, ToolOptions, ToolRegistry};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

/// Platform-safe default global wakeup hotkey.
///
/// On Windows, `Alt+Space` opens the active window's native system menu (and conflicts with
/// PowerToys Run), so Windows defaults to `Ctrl+Alt+Space` while macOS/Linux default to `Alt+Space`.
pub const fn default_global_hotkey() -> &'static str {
    if cfg!(target_os = "windows") {
        "Ctrl+Alt+Space"
    } else {
        "Alt+Space"
    }
}

/// Supported presets for the global wakeup hotkey selector in Settings.
pub const GLOBAL_HOTKEY_PRESETS: &[&str] = &[
    "Ctrl+Alt+Space",
    "Ctrl+Shift+Space",
    "Alt+Shift+Space",
    "Alt+Space",
];

fn default_true() -> bool {
    true
}

/// Formats a single sanitized `key=value` option pair back into pipeline step argument syntax.
pub(crate) fn format_step_arg_pair(k: &str, v: &str) -> String {
    if v.is_empty()
        || v.contains(char::is_whitespace)
        || v.contains('|')
        || v.contains('\'')
        || v.contains('"')
    {
        let escaped = v.replace('\\', "\\\\").replace('"', "\\\"");
        format!("{k}=\"{escaped}\"")
    } else {
        format!("{k}={v}")
    }
}

/// Strips any option keys marked `OptionSpec::secret == true` for `tool_id` from a pipeline step's
/// raw `key=value` argument string so secrets are never persisted to `state.json`.
pub fn sanitize_pipeline_step_arg(registry: &ToolRegistry, tool_id: &str, raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let Some(tool) = registry.get(tool_id) else {
        return String::new();
    };
    let schema = tool.options_schema();
    let secret_keys: Vec<&str> = schema.iter().filter(|s| s.secret).map(|s| s.key).collect();
    if secret_keys.is_empty() {
        return trimmed.to_owned();
    }
    match Pipeline::parse_step_options(trimmed) {
        Ok(pairs) => {
            let mut stripped = false;
            let kept: Vec<String> = pairs
                .into_iter()
                .filter_map(|(k, v)| {
                    if secret_keys.iter().any(|sk| *sk == k) {
                        stripped = true;
                        None
                    } else {
                        Some(format_step_arg_pair(&k, &v))
                    }
                })
                .collect();
            if stripped {
                kept.join(" ")
            } else {
                trimmed.to_owned()
            }
        }
        Err(_) => {
            // While a user is mid-typing a quoted secret (e.g. `secret="abc`), avoid leaking it.
            let lower = trimmed.to_ascii_lowercase();
            if secret_keys
                .iter()
                .any(|sk| lower.contains(&format!("{}=", sk.to_ascii_lowercase())))
            {
                String::new()
            } else {
                trimmed.to_owned()
            }
        }
    }
}

/// Background coalescing writer so UI-thread preference updates never stall on `sync_all()`.
struct DebouncedConfigSaver {
    state: Mutex<SaverState>,
    cvar: Condvar,
}

#[derive(Default)]
struct SaverState {
    pending: Option<(PathBuf, WorkspaceConfig)>,
    deadline: Option<Instant>,
    /// Incremented whenever a new snapshot is enqueued.
    generation: u64,
    /// Last generation written to disk by the worker thread.
    flushed_generation: u64,
    last_save_failed: bool,
    /// Generations up to this watermark bypass the debounce delay and write immediately.
    flush_target: u64,
}

impl DebouncedConfigSaver {
    const DEBOUNCE: Duration = Duration::from_millis(300);

    fn global() -> &'static Arc<Self> {
        static SAVER: OnceLock<Arc<DebouncedConfigSaver>> = OnceLock::new();
        SAVER.get_or_init(|| {
            let saver = Arc::new(Self {
                state: Mutex::new(SaverState::default()),
                cvar: Condvar::new(),
            });
            let worker = Arc::clone(&saver);
            let _ = std::thread::Builder::new()
                .name("ferkit-config-saver".to_owned())
                .spawn(move || Self::worker_loop(&worker));
            saver
        })
    }

    fn worker_loop(this: &Self) {
        loop {
            let task = {
                let mut guard = this
                    .state
                    .lock()
                    .expect("config saver state mutex poisoned");
                loop {
                    if guard.pending.is_none() {
                        guard = this
                            .cvar
                            .wait(guard)
                            .expect("config saver state mutex poisoned while waiting");
                        continue;
                    }
                    let immediate = guard.flush_target > guard.flushed_generation;
                    if !immediate {
                        if let Some(deadline) = guard.deadline {
                            let now = Instant::now();
                            if now < deadline {
                                let (g, _) = this
                                    .cvar
                                    .wait_timeout(guard, deadline - now)
                                    .expect("config saver state mutex poisoned during debounce");
                                guard = g;
                                continue;
                            }
                        }
                    }
                    let generation = guard.generation;
                    guard.deadline = None;
                    break guard
                        .pending
                        .take()
                        .map(|(path, cfg)| (path, cfg, generation));
                }
            };

            if let Some((path, cfg, generation)) = task {
                let result = cfg.save_to(&path);
                if let Err(err) = &result {
                    tracing::warn!(?err, ?path, "failed to persist workspace config");
                }
                let mut guard = this
                    .state
                    .lock()
                    .expect("config saver state mutex poisoned after save");
                guard.last_save_failed = result.is_err();
                guard.flushed_generation = guard.flushed_generation.max(generation);
                this.cvar.notify_all();
            }
        }
    }

    fn enqueue(&self, path: PathBuf, cfg: WorkspaceConfig) {
        let mut guard = self
            .state
            .lock()
            .expect("config saver state mutex poisoned during enqueue");
        guard.generation = guard.generation.saturating_add(1);
        guard.pending = Some((path, cfg));
        guard.deadline = Some(Instant::now() + Self::DEBOUNCE);
        self.cvar.notify_all();
    }

    fn flush(&self) -> bool {
        let mut guard = self
            .state
            .lock()
            .expect("config saver state mutex poisoned during flush");
        let target = guard.generation;
        if guard.flushed_generation >= target && guard.pending.is_none() {
            return !guard.last_save_failed;
        }
        guard.flush_target = guard.flush_target.max(target);
        self.cvar.notify_all();
        let deadline = Instant::now() + Duration::from_secs(3);
        while guard.flushed_generation < target {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let (g, _) = self
                .cvar
                .wait_timeout(guard, deadline - now)
                .expect("config saver state mutex poisoned while waiting for flush");
            guard = g;
        }
        guard.flushed_generation >= target && !guard.last_save_failed
    }
}

/// Persisted desktop window geometry (logical pixels).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowBoundsState {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
}

impl WindowBoundsState {
    pub fn is_valid(self, min_width: f32, min_height: f32) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
            && self.width >= min_width
            && self.height >= min_height
            && self.width <= 16384.0
            && self.height <= 16384.0
    }
}

fn default_favorite_tools() -> Vec<String> {
    vec![
        "json-format".to_owned(),
        "jwt-decode".to_owned(),
        "webhook-verify".to_owned(),
        "qr-generate".to_owned(),
    ]
}

fn default_editor_font_size() -> u16 {
    13
}

/// Named reusable pipeline recipe saved in user config.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPipelineRecipe {
    pub name: String,
    pub steps: Vec<String>,
    #[serde(default)]
    pub step_args: Vec<String>,
}

impl SavedPipelineRecipe {
    pub fn known_steps(&self, registry: &ToolRegistry) -> Self {
        let (steps, step_args) = self
            .steps
            .iter()
            .enumerate()
            .filter_map(|(i, id)| {
                let tool = registry.get(id)?;
                Some((
                    tool.id().to_owned(),
                    self.step_args.get(i).cloned().unwrap_or_default(),
                ))
            })
            .unzip();
        Self {
            name: self.name.clone(),
            steps,
            step_args,
        }
    }

    /// Returns a copy with all secret option keys stripped from every step's argument string.
    pub fn sanitized(&self, registry: &ToolRegistry) -> Self {
        let step_args = self
            .steps
            .iter()
            .enumerate()
            .map(|(idx, tool_id)| {
                let raw = self.step_args.get(idx).map(String::as_str).unwrap_or("");
                sanitize_pipeline_step_arg(registry, tool_id, raw)
            })
            .collect();
        Self {
            name: self.name.clone(),
            steps: self.steps.clone(),
            step_args,
        }
    }
}

fn default_saved_recipes() -> Vec<SavedPipelineRecipe> {
    vec![
        SavedPipelineRecipe {
            name: "URL + Base64 → JSON".to_owned(),
            steps: vec![
                "url-decode".to_owned(),
                "base64-decode".to_owned(),
                "json-format".to_owned(),
            ],
            step_args: vec![String::new(), String::new(), "sort_keys=true".to_owned()],
        },
        SavedPipelineRecipe {
            name: "Gzip → JSON".to_owned(),
            steps: vec!["gzip-decompress".to_owned(), "json-format".to_owned()],
            step_args: vec![String::new(), "sort_keys=true".to_owned()],
        },
        SavedPipelineRecipe {
            name: "Clean + Dedupe + SQL IN".to_owned(),
            steps: vec!["line-tools".to_owned(), "list-convert".to_owned()],
            step_args: vec![
                "trim=true remove_empty=true unique=true".to_owned(),
                "preset=sql-in".to_owned(),
            ],
        },
    ]
}

/// Runtime host integration switches controlling whether the workspace touches OS services.
///
/// Desktop launches enable all three; headless unit/UI tests use [`WorkspaceOptions::isolated`]
/// so test runs never touch the user's real config file, system clipboard, or global hotkeys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkspaceOptions {
    pub persist_config: bool,
    pub enable_clipboard: bool,
    pub enable_global_hotkey: bool,
}

impl WorkspaceOptions {
    pub const fn desktop() -> Self {
        Self {
            persist_config: true,
            enable_clipboard: true,
            enable_global_hotkey: true,
        }
    }

    pub const fn isolated() -> Self {
        Self {
            persist_config: false,
            enable_clipboard: false,
            enable_global_hotkey: false,
        }
    }
}

/// Maximum number of sanitized execution history entries retained in `state.json`.
pub const MAX_EXECUTION_HISTORY: usize = 30;

/// A sanitized, replayable single-tool execution record (secrets stripped).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionHistoryEntry {
    pub tool_id: String,
    #[serde(default)]
    pub options: BTreeMap<String, serde_json::Value>,
    pub duration_ms: u64,
    pub timestamp_secs: u64,
}

/// Maximum size in bytes of a single persisted editor draft (`left` or `right` buffer).
/// Larger buffers are skipped during serialization so `state.json` stays bounded.
pub const MAX_PERSISTED_DRAFT_BYTES: usize = 512 * 1024;

/// Snapshots share Rope storage. Conversion to UTF-8 runs on the saver thread.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DraftText(pub gpui_kit::component::input::Rope);

impl Serialize for DraftText {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0.len() > MAX_PERSISTED_DRAFT_BYTES {
            tracing::debug!(
                bytes = self.0.len(),
                limit = MAX_PERSISTED_DRAFT_BYTES,
                "skipping persistence of oversized draft text"
            );
            serializer.serialize_str("")
        } else {
            serializer.collect_str(&self.0)
        }
    }
}

impl<'de> Deserialize<'de> for DraftText {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(Self(gpui_kit::component::input::Rope::from_str(&text)))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Draft {
    pub left: DraftText,
    pub right: DraftText,
    pub left_cursor: usize,
    pub right_cursor: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedTab {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft: Option<Draft>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pipeline: Option<SavedPipelineRecipe>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<ToolOptions>,
}

/// Persisted workspace preferences, favorites, pipeline recipe, layout, and open tabs saved across restarts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceConfig {
    /// Whether dark theme is active (`true` by default for developer comfort).
    pub dark_mode: bool,
    /// Whether live auto-run on editor changes is enabled.
    pub auto_run: bool,
    /// Last active tool ID (or `"__pipeline__"` when in Visual Pipeline Composer).
    pub active_target: String,
    /// Ordered list of open tab targets (tool IDs or `"__pipeline__"`).
    pub open_tabs: Vec<String>,
    pub active_index: Option<usize>,
    pub restore_inputs: bool,
    pub tab_sessions: Vec<SavedTab>,
    pub welcome_seen: bool,
    pub check_updates: bool,
    /// Saved pipeline step tool IDs for the Visual Recipe Composer.
    pub pipeline_steps: Vec<String>,
    /// Optional `key=value` argument strings corresponding 1:1 with `pipeline_steps`.
    #[serde(default)]
    pub pipeline_step_args: Vec<String>,
    /// Pinned favorite tool IDs displayed at the top of the left sidebar.
    #[serde(default = "default_favorite_tools")]
    pub favorite_tools: Vec<String>,
    /// Preferred UI locale code (`en`, `zh-CN`, `zh-TW`, `ja`, `ko`). `None` auto-detects OS locale.
    #[serde(default)]
    pub locale: Option<String>,
    /// Whether code editors wrap long lines visually.
    #[serde(default)]
    pub soft_wrap: bool,
    /// Editor monospace font size in pixels (`10..=24`, default `13`).
    #[serde(default = "default_editor_font_size")]
    pub editor_font_size: u16,
    /// Recently used tool IDs (MRU order, capped at 8).
    #[serde(default)]
    pub recent_tools: Vec<String>,
    /// Named pipeline recipes saved by the user for one-click loading.
    #[serde(default = "default_saved_recipes")]
    pub saved_recipes: Vec<SavedPipelineRecipe>,
    /// Last desktop window position, size, and maximized state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_bounds: Option<WindowBoundsState>,
    /// Last resized sidebar width in logical pixels (`180.0..=420.0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar_width: Option<f32>,
    /// Whether the left tool sidebar is currently collapsed.
    #[serde(default)]
    pub sidebar_collapsed: bool,
    /// Dual-pane input/output horizontal split ratio (`0.2..=0.8`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split_ratio: Option<f32>,
    /// Persisted per-tool non-default, non-secret options.
    /// Sensitive fields (`OptionSpec::secret == true`) are strictly stripped before saving and on load.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tool_options: BTreeMap<String, ToolOptions>,
    /// Whether FerKit automatically reads the system clipboard on launch and global hotkey wakeup
    /// to show Smart Detect suggestions.
    #[serde(default = "default_true")]
    pub auto_detect_clipboard: bool,
    /// Whether the system-wide global wakeup hotkey is registered.
    #[serde(default = "default_true")]
    pub global_hotkey_enabled: bool,
    /// Custom global wakeup hotkey combo (e.g. `"Ctrl+Alt+Space"`). `None` uses the platform default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub global_hotkey: Option<String>,
    /// Sanitized single-tool execution history (newest first, capped at 30, secrets stripped).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub execution_history: Vec<ExecutionHistoryEntry>,
}

impl Default for WorkspaceConfig {
    fn default() -> Self {
        Self {
            dark_mode: true,
            auto_run: true,
            active_target: "json-format".to_owned(),
            active_index: None,
            restore_inputs: false,
            tab_sessions: Vec::new(),
            welcome_seen: false,
            check_updates: false,
            open_tabs: vec![
                "json-format".to_owned(),
                "text-diff".to_owned(),
                "__pipeline__".to_owned(),
            ],
            pipeline_steps: vec![
                "url-decode".to_owned(),
                "base64-decode".to_owned(),
                "json-format".to_owned(),
            ],
            pipeline_step_args: vec![String::new(), String::new(), "sort_keys=true".to_owned()],
            favorite_tools: default_favorite_tools(),
            locale: None,
            soft_wrap: false,
            editor_font_size: default_editor_font_size(),
            recent_tools: Vec::new(),
            saved_recipes: default_saved_recipes(),
            window_bounds: None,
            sidebar_width: None,
            sidebar_collapsed: false,
            split_ratio: None,
            tool_options: BTreeMap::new(),
            auto_detect_clipboard: true,
            global_hotkey_enabled: true,
            global_hotkey: None,
            execution_history: Vec::new(),
        }
    }
}

impl WorkspaceConfig {
    /// Extracts only non-default, non-secret tool option overrides suitable for persisting to disk.
    pub fn capture_non_secret_tool_options(
        registry: &ToolRegistry,
        option_values: &HashMap<&'static str, ToolOptions>,
    ) -> BTreeMap<String, ToolOptions> {
        let mut persisted = BTreeMap::new();
        for tool in registry.list() {
            let Some(current) = option_values.get(tool.id()) else {
                continue;
            };
            let schema = tool.options_schema();
            if schema.is_empty() {
                continue;
            }
            let safe = current.without_secrets(&schema);
            let defaults = ToolOptions::from_defaults(&schema).without_secrets(&schema);
            let mut diff = ToolOptions::new();
            for (k, v) in safe.iter() {
                if defaults.get(k) != Some(v) {
                    diff.insert(k, v.clone());
                }
            }
            if !diff.is_empty() {
                persisted.insert(tool.id().to_owned(), diff);
            }
        }
        persisted
    }

    /// Sanitizes loaded `tool_options` against `registry`, removing unknown tools/keys and
    /// stripping every option marked `OptionSpec::secret == true` so secrets are never restored.
    pub fn sanitize_tool_options(&mut self, registry: &ToolRegistry) {
        let mut clean = BTreeMap::new();
        for (tool_id, opts) in &self.tool_options {
            let Some(tool) = registry.get(tool_id) else {
                continue;
            };
            let schema = tool.options_schema();
            let safe = opts.without_secrets(&schema);
            let mut valid = ToolOptions::new();
            for (k, v) in safe.iter() {
                if schema.iter().any(|s| s.key == k && !s.secret) {
                    valid.insert(k, v.clone());
                }
            }
            if !valid.is_empty() {
                clean.insert(tool.id().to_owned(), valid);
            }
        }
        self.tool_options = clean;
        self.sanitize_pipeline_secrets(registry);
        self.sanitize_execution_history(registry);
    }

    /// Sanitizes `execution_history`: drops unknown tools, strips secret/unknown option keys,
    /// and truncates to [`MAX_EXECUTION_HISTORY`].
    pub fn sanitize_execution_history(&mut self, registry: &ToolRegistry) {
        let mut clean = Vec::with_capacity(self.execution_history.len().min(MAX_EXECUTION_HISTORY));
        for entry in &self.execution_history {
            let Some(tool) = registry.get(&entry.tool_id) else {
                continue;
            };
            let schema = tool.options_schema();
            let mut options = BTreeMap::new();
            for (k, v) in &entry.options {
                if let Some(spec) = schema.iter().find(|s| s.key == k && !s.secret) {
                    if spec.parse_json(v).is_ok() {
                        options.insert(k.clone(), v.clone());
                    }
                }
            }
            clean.push(ExecutionHistoryEntry {
                tool_id: tool.id().to_owned(),
                options,
                duration_ms: entry.duration_ms,
                timestamp_secs: entry.timestamp_secs,
            });
            if clean.len() >= MAX_EXECUTION_HISTORY {
                break;
            }
        }
        self.execution_history = clean;
    }

    /// Strips any secret option keys from both `pipeline_step_args` and `saved_recipes`.
    pub fn sanitize_pipeline_secrets(&mut self, registry: &ToolRegistry) {
        self.pipeline_step_args = self
            .pipeline_steps
            .iter()
            .enumerate()
            .map(|(idx, tool_id)| {
                let raw = self
                    .pipeline_step_args
                    .get(idx)
                    .map(String::as_str)
                    .unwrap_or("");
                sanitize_pipeline_step_arg(registry, tool_id, raw)
            })
            .collect();
        for (idx, tab) in self.tab_sessions.iter_mut().enumerate() {
            if !self.restore_inputs {
                tab.draft = None;
            }
            if let Some(recipe) = &mut tab.pipeline {
                *recipe = recipe.sanitized(registry);
            }
            if let Some(opts) = tab.options.take() {
                if let Some(tool) = self.open_tabs.get(idx).and_then(|id| registry.get(id)) {
                    let mut filtered = ToolOptions::new();
                    for spec in tool.options_schema().iter().filter(|spec| !spec.secret) {
                        if let Some(value) = opts.get(spec.key) {
                            filtered.insert(spec.key, value.clone());
                        }
                    }
                    tab.options = Some(filtered);
                }
            }
        }
        for recipe in &mut self.saved_recipes {
            *recipe = recipe.sanitized(registry);
        }
    }

    /// Resolves the active global hotkey combo string (custom override or platform-safe default).
    pub fn resolved_global_hotkey(&self) -> &str {
        self.global_hotkey
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(default_global_hotkey())
    }

    pub fn config_path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join("ferkit").join("state.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<Self>(&s).ok())
            .unwrap_or_default()
    }

    /// Schedules a debounced background atomic save so UI interactions never block on disk `fsync`.
    pub fn save(&self) {
        if let Some(path) = Self::config_path() {
            DebouncedConfigSaver::global().enqueue(path, self.clone());
        }
    }

    /// Blocks briefly (up to 3s) until any pending debounced config write finishes on disk.
    /// Called on workspace drop and explicit application quit so recent edits are never lost.
    pub fn flush_pending_saves() -> bool {
        DebouncedConfigSaver::global().flush()
    }

    /// Atomically writes configuration to `path` via `tempfile::NamedTempFile::new_in` + `persist`
    /// so crashes or concurrent saves never leave a truncated `state.json`, and Windows overwrites
    /// existing targets via `MOVEFILE_REPLACE_EXISTING`.
    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let mut tmp = NamedTempFile::new_in(parent)?;
        tmp.write_all(json.as_bytes())?;
        tmp.flush()?;
        tmp.as_file().sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            tmp.as_file()
                .set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        tmp.persist(path).map_err(|e| e.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::WorkspaceConfig;

    #[test]
    fn config_atomic_save_and_load_roundtrip() {
        let tmp_dir = std::env::temp_dir().join(format!("ferkit-cfg-test-{}", std::process::id()));
        let cfg_path = tmp_dir.join("state.json");
        let _ = std::fs::remove_dir_all(&tmp_dir);

        let mut cfg = WorkspaceConfig {
            dark_mode: false,
            auto_run: false,
            active_target: "x509-decode".to_owned(),
            soft_wrap: true,
            editor_font_size: 16,
            recent_tools: vec!["jwt-decode".to_owned(), "color-convert".to_owned()],
            ..WorkspaceConfig::default()
        };
        cfg.favorite_tools.push("curl-parse".to_owned());
        cfg.saved_recipes.push(super::SavedPipelineRecipe {
            name: "Custom Flow".to_owned(),
            steps: vec!["base64-decode".to_owned(), "json-format".to_owned()],
            step_args: vec![String::new(), "sort_keys=true".to_owned()],
        });

        cfg.save_to(&cfg_path).expect("atomic save should succeed");
        let loaded = WorkspaceConfig::load_from(&cfg_path);
        assert_eq!(loaded, cfg);

        // Regression test (I-01): overwriting an existing state.json must succeed on all platforms
        // including Windows where std::fs::rename fails when the destination already exists.
        cfg.dark_mode = true;
        cfg.editor_font_size = 18;
        cfg.active_target = "jwt-decode".to_owned();
        cfg.save_to(&cfg_path)
            .expect("second atomic save overwriting existing file should succeed");
        let reloaded = WorkspaceConfig::load_from(&cfg_path);
        assert_eq!(reloaded, cfg);

        // Backward-compatibility check: older state.json lacking newer fields loads with defaults.
        let legacy_json = r#"{
            "dark_mode": true,
            "auto_run": true,
            "active_target": "json-format",
            "open_tabs": ["json-format"],
            "pipeline_steps": ["base64-decode"]
        }"#;
        let legacy_path = tmp_dir.join("legacy.json");
        std::fs::write(&legacy_path, legacy_json).unwrap();
        let legacy_loaded = WorkspaceConfig::load_from(&legacy_path);
        assert!(!legacy_loaded.soft_wrap);
        assert_eq!(legacy_loaded.editor_font_size, 13);
        assert!(legacy_loaded.recent_tools.is_empty());
        assert_eq!(legacy_loaded.saved_recipes.len(), 3);
        assert!(legacy_loaded.window_bounds.is_none());
        assert!(legacy_loaded.sidebar_width.is_none());
        assert!(!legacy_loaded.sidebar_collapsed);
        assert!(legacy_loaded.split_ratio.is_none());
        assert!(legacy_loaded.tool_options.is_empty());
        assert!(legacy_loaded.auto_detect_clipboard);
        assert!(legacy_loaded.global_hotkey_enabled);
        assert!(legacy_loaded.global_hotkey.is_none());

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn pipeline_recipe_and_step_args_strip_secret_options() {
        use ferkit_core::ToolRegistry;

        let registry = ToolRegistry::with_builtin_tools();
        let recipe = super::SavedPipelineRecipe {
            name: "Sensitive Flow".to_owned(),
            steps: vec![
                "aes-gcm".to_owned(),
                "webhook-verify".to_owned(),
                "json-format".to_owned(),
            ],
            step_args: vec![
                "cipher=chacha20-poly1305 key=deadbeef00112233".to_owned(),
                "provider=stripe secret=\"whsec_super_secret\"".to_owned(),
                "sort_keys=true indent=4".to_owned(),
            ],
        };

        let sanitized = recipe.sanitized(&registry);
        assert_eq!(sanitized.step_args[0], "cipher=chacha20-poly1305");
        assert!(!sanitized.step_args[0].contains("deadbeef"));
        assert_eq!(sanitized.step_args[1], "provider=stripe");
        assert!(!sanitized.step_args[1].contains("whsec_super_secret"));
        assert_eq!(sanitized.step_args[2], "sort_keys=true indent=4");

        // Unclosed quote mid-typing containing a secret key must also be redacted.
        let mid_typing = super::sanitize_pipeline_step_arg(
            &registry,
            "webhook-verify",
            "provider=stripe secret=\"unclosed",
        );
        assert!(mid_typing.is_empty());
    }

    #[test]
    fn debounced_saver_coalesces_and_flushes_latest_snapshot() {
        let tmp_dir =
            std::env::temp_dir().join(format!("ferkit-debounce-test-{}", std::process::id()));
        let cfg_path = tmp_dir.join("state.json");
        let _ = std::fs::remove_dir_all(&tmp_dir);

        let saver = super::DebouncedConfigSaver::global();
        for size in 11u16..=18u16 {
            let cfg = WorkspaceConfig {
                editor_font_size: size,
                ..WorkspaceConfig::default()
            };
            saver.enqueue(cfg_path.clone(), cfg);
        }
        saver.flush();

        let loaded = WorkspaceConfig::load_from(&cfg_path);
        assert_eq!(loaded.editor_font_size, 18);
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn config_persists_layout_and_strips_secret_tool_options() {
        use std::collections::HashMap;

        use ferkit_core::{OptionValue, ToolOptions, ToolRegistry};

        let registry = ToolRegistry::with_builtin_tools();
        let mut option_values: HashMap<&'static str, ToolOptions> = HashMap::new();

        // Non-secret overrides for json-format should be persisted.
        let mut json_opts =
            ToolOptions::from_defaults(&registry.get("json-format").unwrap().options_schema());
        json_opts.insert("indent", OptionValue::Int(4));
        json_opts.insert("sort_keys", OptionValue::Bool(true));
        option_values.insert("json-format", json_opts);

        // Secret fields on aes-gcm (`key`) and webhook-verify (`secret`) must NEVER persist.
        let mut aes_opts =
            ToolOptions::from_defaults(&registry.get("aes-gcm").unwrap().options_schema());
        aes_opts.insert(
            "key",
            OptionValue::Text("00112233445566778899aabbccddeeff".to_owned()),
        );
        aes_opts.insert("cipher", OptionValue::Text("chacha20-poly1305".to_owned()));
        option_values.insert("aes-gcm", aes_opts);

        let mut wh_opts =
            ToolOptions::from_defaults(&registry.get("webhook-verify").unwrap().options_schema());
        wh_opts.insert("secret", OptionValue::Text("super-secret-value".to_owned()));
        wh_opts.insert("provider", OptionValue::Text("stripe".to_owned()));
        option_values.insert("webhook-verify", wh_opts);

        let persisted = WorkspaceConfig::capture_non_secret_tool_options(&registry, &option_values);
        let serialized = serde_json::to_string(&persisted).unwrap();
        assert!(!serialized.contains("00112233445566778899aabbccddeeff"));
        assert!(!serialized.contains("super-secret-value"));
        assert_eq!(
            persisted.get("json-format").and_then(|o| o.get("indent")),
            Some(&OptionValue::Int(4))
        );
        assert_eq!(
            persisted.get("aes-gcm").and_then(|o| o.get("cipher")),
            Some(&OptionValue::Text("chacha20-poly1305".to_owned()))
        );
        assert!(persisted
            .get("aes-gcm")
            .and_then(|o| o.get("key"))
            .is_none());
        assert!(persisted
            .get("webhook-verify")
            .and_then(|o| o.get("secret"))
            .is_none());

        // Sanitize on load must also strip any manually-injected secret keys from disk.
        let mut cfg = WorkspaceConfig {
            window_bounds: Some(super::WindowBoundsState {
                x: 120.0,
                y: 80.0,
                width: 1440.0,
                height: 900.0,
                maximized: false,
            }),
            sidebar_width: Some(300.0),
            sidebar_collapsed: true,
            split_ratio: Some(0.45),
            tool_options: persisted,
            ..WorkspaceConfig::default()
        };
        cfg.tool_options
            .entry("aes-gcm".to_owned())
            .or_default()
            .insert("key", OptionValue::Text("injected-secret".to_owned()));
        cfg.sanitize_tool_options(&registry);
        assert!(cfg
            .tool_options
            .get("aes-gcm")
            .and_then(|o| o.get("key"))
            .is_none());
    }

    #[test]
    fn oversized_draft_is_not_persisted_while_small_draft_roundtrips() {
        use gpui_kit::component::input::Rope;

        let tmp_dir =
            std::env::temp_dir().join(format!("ferkit-draft-limit-test-{}", std::process::id()));
        let cfg_path = tmp_dir.join("state.json");
        let _ = std::fs::remove_dir_all(&tmp_dir);

        let small_text = "hello ferkit small draft";
        let oversized_text = "x".repeat(super::MAX_PERSISTED_DRAFT_BYTES + 1);

        let cfg = WorkspaceConfig {
            restore_inputs: true,
            tab_sessions: vec![super::SavedTab {
                draft: Some(super::Draft {
                    left: super::DraftText(Rope::from_str(small_text)),
                    right: super::DraftText(Rope::from_str(&oversized_text)),
                    left_cursor: 5,
                    right_cursor: 0,
                }),
                pipeline: None,
                options: None,
            }],
            ..WorkspaceConfig::default()
        };

        cfg.save_to(&cfg_path).expect("save should succeed");
        let raw_json = std::fs::read_to_string(&cfg_path).expect("read state.json");
        assert!(raw_json.contains(small_text));
        assert!(raw_json.len() < super::MAX_PERSISTED_DRAFT_BYTES);

        let loaded = WorkspaceConfig::load_from(&cfg_path);
        let loaded_draft = loaded
            .tab_sessions
            .first()
            .and_then(|t| t.draft.as_ref())
            .expect("draft should exist");
        assert_eq!(loaded_draft.left.0.to_string(), small_text);
        assert_eq!(loaded_draft.right.0.len(), 0);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&cfg_path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn execution_history_persists_caps_at_30_and_strips_secrets() {
        use std::collections::BTreeMap;

        use ferkit_core::ToolRegistry;

        let registry = ToolRegistry::with_builtin_tools();
        let tmp_dir =
            std::env::temp_dir().join(format!("ferkit-history-cfg-test-{}", std::process::id()));
        let cfg_path = tmp_dir.join("state.json");
        let _ = std::fs::remove_dir_all(&tmp_dir);

        let mut entries = Vec::new();
        let mut wh_opts = BTreeMap::new();
        wh_opts.insert("provider".to_owned(), serde_json::json!("stripe"));
        wh_opts.insert("secret".to_owned(), serde_json::json!("whsec_top_secret"));
        wh_opts.insert("unknown_key".to_owned(), serde_json::json!(true));
        entries.push(super::ExecutionHistoryEntry {
            tool_id: "webhook-verify".to_owned(),
            options: wh_opts,
            duration_ms: 4,
            timestamp_secs: 1_700_000_100,
        });
        entries.push(super::ExecutionHistoryEntry {
            tool_id: "nonexistent-tool".to_owned(),
            options: BTreeMap::new(),
            duration_ms: 1,
            timestamp_secs: 1_700_000_099,
        });
        for i in 0..35u64 {
            let mut opts = BTreeMap::new();
            opts.insert("indent".to_owned(), serde_json::json!(4));
            entries.push(super::ExecutionHistoryEntry {
                tool_id: "json-format".to_owned(),
                options: opts,
                duration_ms: i,
                timestamp_secs: 1_700_000_050 - i,
            });
        }

        let mut cfg = WorkspaceConfig {
            execution_history: entries,
            ..WorkspaceConfig::default()
        };
        cfg.sanitize_tool_options(&registry);
        assert_eq!(cfg.execution_history.len(), super::MAX_EXECUTION_HISTORY);
        assert_eq!(cfg.execution_history[0].tool_id, "webhook-verify");
        assert_eq!(
            cfg.execution_history[0].options.get("provider"),
            Some(&serde_json::json!("stripe"))
        );
        assert!(!cfg.execution_history[0].options.contains_key("secret"));
        assert!(!cfg.execution_history[0].options.contains_key("unknown_key"));

        cfg.save_to(&cfg_path).expect("save should succeed");
        let raw = std::fs::read_to_string(&cfg_path).expect("read saved state");
        assert!(!raw.contains("whsec_top_secret"));

        let loaded = WorkspaceConfig::load_from(&cfg_path);
        assert_eq!(loaded.execution_history, cfg.execution_history);
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
