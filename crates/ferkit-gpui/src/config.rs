//! Persistent desktop user configuration (`~/.config/ferkit/state.json` or OS equivalent).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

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

/// Persisted workspace preferences, favorites, pipeline recipe, and open tabs saved across restarts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
        }
    }
}

impl WorkspaceConfig {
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
            let _ = self.save_to(&path);
        }
    }

    /// Atomically writes configuration to `path` via a sibling temporary file + rename so
    /// crashes or concurrent saves never leave a truncated `state.json`.
    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let pid = std::process::id();
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("state.json");
        let tmp_path = path.with_file_name(format!(".{file_name}.{pid}.tmp"));
        fs::write(&tmp_path, json)?;
        fs::rename(&tmp_path, path)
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

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
