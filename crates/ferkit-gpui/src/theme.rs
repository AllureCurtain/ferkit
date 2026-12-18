//! Semantic theme constants, layout dimensions, platform shortcut helpers, and syntax language routing.

use ferkit_core::ToolCategory;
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

/// Formats a platform-native primary modifier shortcut label (`⌘O` on macOS, `Ctrl+O` elsewhere).
pub fn shortcut_label(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{key}")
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

/// Selects Tree-sitter syntax highlighting language `(input_lang, output_lang)` for a tool.
pub fn highlighter_languages_for_tool(
    tool_id: &str,
    from_opt: Option<&str>,
    to_opt: Option<&str>,
) -> (&'static str, &'static str) {
    match tool_id {
        "json-format"
        | "json-query"
        | "json-diff"
        | "json-schema-validate"
        | "json-repair"
        | "json-flatten"
        | "json-patch-apply"
        | "json-path"
        | "har-sanitize" => ("json", "json"),
        "data-convert" => {
            let in_lang = match from_opt.unwrap_or("auto") {
                "yaml" => "yaml",
                "toml" => "toml",
                "json" => "json",
                "xml" => "html",
                _ => "text",
            };
            let out_lang = match to_opt.unwrap_or("json") {
                "yaml" => "yaml",
                "toml" => "toml",
                "json" => "json",
                "xml" => "html",
                _ => "text",
            };
            (in_lang, out_lang)
        }
        "table-convert" => {
            let in_lang = match from_opt.unwrap_or("auto") {
                "json" => "json",
                "markdown" => "markdown",
                _ => "text",
            };
            let out_lang = match to_opt.unwrap_or("markdown") {
                "json" => "json",
                "markdown" => "markdown",
                "html" => "html",
                "sql-insert" => "sql",
                _ => "text",
            };
            (in_lang, out_lang)
        }
        "i18n-convert" => {
            let in_lang = match from_opt.unwrap_or("auto") {
                "android-xml" => "html",
                "json" => "json",
                _ => "text",
            };
            let out_lang = match to_opt.unwrap_or("json") {
                "android-xml" => "html",
                "json" => "json",
                _ => "text",
            };
            (in_lang, out_lang)
        }
        "php-serialize" => match to_opt.unwrap_or("auto") {
            "json-to-serialize" | "json-to-php-array" => ("json", "text"),
            _ => ("text", "json"),
        },
        "env-convert" => {
            let in_lang = match from_opt.unwrap_or("auto") {
                "yaml" => "yaml",
                "toml" => "toml",
                "json" => "json",
                "dotenv" | "auto" => "bash",
                _ => "text",
            };
            let out_lang = match to_opt.unwrap_or("json") {
                "yaml" => "yaml",
                "toml" => "toml",
                "json" => "json",
                "dotenv" | "shell-export" | "docker-args" => "bash",
                _ => "text",
            };
            (in_lang, out_lang)
        }
        "env-diff" => ("bash", "text"),
        "json-schema-gen" => {
            let out_lang = match to_opt.unwrap_or("rust-serde") {
                "rust-serde" => "rust",
                "typescript" | "zod" => "typescript",
                "go-struct" => "go",
                "python-pydantic" => "python",
                "sql-ddl" => "sql",
                "json-schema" => "json",
                _ => "text",
            };
            ("json", out_lang)
        }
        "binary-codec" => {
            if from_opt == Some("protobuf-wire") || to_opt == Some("binary-to-json") {
                ("text", "json")
            } else {
                ("json", "text")
            }
        }
        "markdown-html" => {
            let out_lang = match to_opt.unwrap_or("html") {
                "html" => "html",
                "toc" => "markdown",
                _ => "text",
            };
            ("markdown", out_lang)
        }
        "html-to-markdown" => ("html", "markdown"),
        "code-format" => {
            let lang = match from_opt.unwrap_or("auto") {
                "css" => "css",
                "html" => "html",
                "js" => "javascript",
                _ => "text",
            };
            (lang, lang)
        }
        "docker-compose" => match to_opt.unwrap_or("auto") {
            "compose-to-run" => ("yaml", "bash"),
            "run-to-compose" => ("bash", "yaml"),
            _ => ("text", "yaml"),
        },
        "list-convert" => {
            let out_lang = match to_opt.unwrap_or("sql-in") {
                "sql-in" | "sql-in-num" => "sql",
                "json-array" => "json",
                "yaml-list" => "yaml",
                "rust-vec" => "rust",
                "python-list" => "python",
                "go-slice" => "go",
                _ => "text",
            };
            ("text", out_lang)
        }
        "qr-generate" | "barcode-gen" => {
            let out_lang = if to_opt == Some("svg") {
                "html"
            } else {
                "text"
            };
            ("text", out_lang)
        }
        "svg-placeholder" => {
            let out_lang = match to_opt.unwrap_or("svg") {
                "svg" | "html-img" => "html",
                _ => "text",
            };
            ("text", out_lang)
        }
        "lorem-gen" => {
            let out_lang = if to_opt == Some("mock-users-json") {
                "json"
            } else {
                "text"
            };
            ("text", out_lang)
        }
        "pem-jwk" => match to_opt.unwrap_or("auto") {
            "jwk-to-pem" => ("json", "text"),
            _ => ("text", "json"),
        },
        "jwt-sign" => ("json", "text"),
        "text-diff" => ("text", "diff"),
        "sql-format" | "sql-bind" => ("sql", "sql"),
        "xml-format" | "saml-decode" => ("html", "html"),
        "svg-jsx" => match to_opt.unwrap_or("to-jsx") {
            "svg-to-css" => ("html", "css"),
            "svg-minify" => ("html", "html"),
            _ => ("html", "typescript"),
        },
        "meta-tags" => match to_opt.unwrap_or("html-meta") {
            "robots-txt" => ("text", "text"),
            _ => ("text", "html"),
        },
        "cheatsheet" => ("text", "markdown"),
        "jwt-decode" | "x509-decode" | "totp" | "webhook-verify" | "http-headers"
        | "user-agent" | "url-parse" | "ip-cidr" | "http-status" | "color-convert"
        | "number-base" | "chmod-calc" | "text-stats" | "case-convert" | "timestamp"
        | "cron-explain" | "regex-test" | "password-hash" | "keygen" | "basic-auth"
        | "kdf-derive" | "id-inspect" | "net-lookup" | "math-bitwise" | "image-inspect"
        | "list-compare" | "oauth-pkce" | "email-inspect" | "cookie-parse" | "db-conn-str"
        | "dns-records" | "text-similarity" | "llm-token" | "semver-tool" | "duration-sla" => {
            ("text", "json")
        }
        "curl-parse" => {
            let out_lang = match to_opt.unwrap_or("json") {
                "fetch" => "javascript",
                "reqwest" => "rust",
                "python-requests" => "python",
                _ => "json",
            };
            ("bash", out_lang)
        }
        PIPELINE_TARGET_ID => ("text", "json"),
        _ => ("text", "text"),
    }
}
