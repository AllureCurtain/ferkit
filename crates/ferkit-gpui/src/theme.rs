//! Semantic theme constants, layout dimensions, platform shortcut helpers, and syntax language routing.

use ferkit_core::{ToolCategory, ToolOptions, ToolRegistry};
use gpui_kit::component::input::{Rope, RopeExt as _};
use gpui_kit::component::IconName;

pub const DEFAULT_WINDOW_WIDTH: f32 = 1340.0;
pub const DEFAULT_WINDOW_HEIGHT: f32 = 860.0;
pub const MIN_WINDOW_WIDTH: f32 = 960.0;
pub const MIN_WINDOW_HEIGHT: f32 = 640.0;

pub const SIDEBAR_WIDTH: f32 = 264.0;
pub const PALETTE_WIDTH: f32 = 640.0;

/// Special target identifier representing the Visual Pipeline (Recipe) Composer tab.
pub const PIPELINE_TARGET_ID: &str = "__pipeline__";

/// Debounce delay applied to live auto-run editor edits so rapid typing or pasting
/// 100K+ lines does not spawn redundant parses on every keystroke.
pub const AUTO_RUN_DEBOUNCE_MS: u64 = 60;

/// Formats a platform-native primary modifier shortcut label (`⌘O`, `⌘⇧D`, `⌘↵` on macOS;
/// `Ctrl+O`, `Ctrl+Shift+D`, `Ctrl+Enter` on Windows/Linux).
pub fn shortcut_label(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{key}")
    } else if let Some(rest) = key.strip_prefix('⇧') {
        let normalized = if rest == "↵" { "Enter" } else { rest };
        format!("Ctrl+Shift+{normalized}")
    } else if key == "↵" {
        "Ctrl+Enter".to_owned()
    } else {
        format!("Ctrl+{key}")
    }
}

/// Maps each `ToolCategory` to a default icon bundled in `gpui-kit-assets`.
pub fn category_icon(category: ToolCategory) -> IconName {
    match category {
        ToolCategory::JsonData => IconName::FileText,
        ToolCategory::Codec => IconName::Replace,
        ToolCategory::CryptoAuth => IconName::Cpu,
        ToolCategory::NetworkWeb => IconName::Globe,
        ToolCategory::TextDiff => IconName::File,
        ToolCategory::FormatDev => IconName::Palette,
        ToolCategory::TimeSchedule => IconName::Calendar,
        ToolCategory::Generator => IconName::Star,
        ToolCategory::TableData => IconName::FileText,
        ToolCategory::ImageDesign => IconName::Palette,
        ToolCategory::FileDocs => IconName::File,
    }
}

/// Formats byte lengths into compact human-readable strings for pane status headers.
pub fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MiB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Computes `(lines, bytes)` in O(log N) directly from a `Rope` without copying buffer text.
pub fn rope_metrics(rope: &Rope) -> (usize, usize) {
    let bytes = rope.len();
    let lines = if bytes == 0 { 0 } else { rope.lines_len() };
    (lines, bytes)
}

/// Resolves Tree-sitter syntax highlighting `(input_lang, output_lang)` directly from the tool's
/// `Tool::syntax_languages` metadata (with `"text"` fallback and pipeline default).
pub fn resolve_syntax_languages(
    registry: &ToolRegistry,
    target_id: &str,
    options: Option<&ToolOptions>,
) -> (&'static str, &'static str) {
    if target_id == PIPELINE_TARGET_ID {
        return ("text", "json");
    }
    let Some(tool) = registry.get(target_id) else {
        return ("text", "text");
    };
    let default_opts;
    let opts = match options {
        Some(o) => o,
        None => {
            default_opts = ToolOptions::from_defaults(&tool.options_schema());
            &default_opts
        }
    };
    let (in_lang, out_lang) = tool.syntax_languages(opts);
    (in_lang.unwrap_or("text"), out_lang.unwrap_or("text"))
}
