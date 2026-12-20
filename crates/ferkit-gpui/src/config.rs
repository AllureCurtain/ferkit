//! Persistent desktop user configuration (`~/.config/ferkit/state.json` or OS equivalent).

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use ferkit_core::{ToolOptions, ToolRegistry};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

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

    #[cfg(test)]
    pub const fn isolated() -> Self {
        Self {
            persist_config: false,
            enable_clipboard: false,
            enable_global_hotkey: false,
        }
    }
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
}

impl Default for WorkspaceConfig {
    fn default() -> Self {
        Self {
            dark_mode: true,
            auto_run: true,
            active_target: "json-format".to_owned(),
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

    pub fn save(&self) {
        if let Some(path) = Self::config_path() {
            if let Err(err) = self.save_to(&path) {
                tracing::warn!(?err, ?path, "failed to persist workspace config");
            }
        }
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
}
