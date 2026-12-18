//! Core `Tool` trait, inputs/outputs, categories, and detection confidence types.

use std::borrow::Cow;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use ropey::Rope;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};

/// Logical grouping for sidebar navigation and CLI discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCategory {
    JsonData,
    Codec,
    CryptoAuth,
    NetworkWeb,
    TextDiff,
    FormatDev,
    TimeSchedule,
    Generator,
}

impl ToolCategory {
    /// All built-in categories in canonical display order.
    pub const ALL: [Self; 8] = [
        Self::JsonData,
        Self::Codec,
        Self::CryptoAuth,
        Self::NetworkWeb,
        Self::TextDiff,
        Self::FormatDev,
        Self::TimeSchedule,
        Self::Generator,
    ];

    pub fn slug(&self) -> &'static str {
        match self {
            Self::JsonData => "json-data",
            Self::Codec => "codec",
            Self::CryptoAuth => "crypto-auth",
            Self::NetworkWeb => "network-web",
            Self::TextDiff => "text-diff",
            Self::FormatDev => "format-dev",
            Self::TimeSchedule => "time-schedule",
            Self::Generator => "generator",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        let normalized = slug.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|c| c.slug() == normalized)
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::JsonData => "JSON & Data Formats",
            Self::Codec => "Encoders & Compression",
            Self::CryptoAuth => "Auth, Hashing & Certs",
            Self::NetworkWeb => "Network, URL & HTTP",
            Self::TextDiff => "Text, Regex & Diff",
            Self::FormatDev => "SQL, XML, Markdown & Base",
            Self::TimeSchedule => "Time & Cron",
            Self::Generator => "IDs, QR & Generators",
        }
    }
}

/// Heuristic confidence score in `[0.0, 1.0]` used by Smart Detection.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct Confidence(f32);

impl Confidence {
    pub const NONE: Self = Self(0.0);

    #[inline]
    pub fn new(score: f32) -> Self {
        if score.is_nan() {
            Self::NONE
        } else {
            Self(score.clamp(0.0, 1.0))
        }
    }

    #[inline]
    pub fn score(self) -> f32 {
        self.0
    }

    #[inline]
    pub fn is_match(self) -> bool {
        self.0 >= 0.50
    }
}

/// Input payload accepted by a tool.
///
/// Supports O(1)-cloned `Rope` buffers from GPUI large-text editors, streaming `File` handles
/// for constant-memory hashing of multi-GB binaries, plain strings for CLI pipes,
/// and two-pane `(left, right)` inputs (`Pair` or `RopePair`) for Diff comparison.
#[derive(Debug, Clone)]
pub enum ToolInput {
    Empty,
    Text(String),
    Rope(Rope),
    File(PathBuf),
    Pair { left: String, right: String },
    RopePair { left: Rope, right: Rope },
}

impl ToolInput {
    pub fn from_text(text: impl Into<String>) -> Self {
        Self::Text(text.into())
    }

    pub fn from_rope(rope: Rope) -> Self {
        Self::Rope(rope)
    }

    pub fn from_file(path: impl Into<PathBuf>) -> Self {
        Self::File(path.into())
    }

    pub fn from_pair(left: impl Into<String>, right: impl Into<String>) -> Self {
        Self::Pair {
            left: left.into(),
            right: right.into(),
        }
    }

    pub fn from_rope_pair(left: Rope, right: Rope) -> Self {
        Self::RopePair { left, right }
    }

    /// Borrows single-pane UTF-8 text without allocating whenever contiguous in memory,
    /// returning a proper `ToolError` if reading a `ToolInput::File` fails.
    pub fn try_borrow_text(&self) -> ToolResult<Cow<'_, str>> {
        match self {
            Self::Empty => Ok(Cow::Borrowed("")),
            Self::Text(s) => Ok(Cow::Borrowed(s.as_str())),
            Self::Rope(r) => match r.as_str() {
                Some(s) => Ok(Cow::Borrowed(s)),
                None => Ok(Cow::Owned(r.to_string())),
            },
            Self::File(path) => {
                let text = std::fs::read_to_string(path).map_err(|e| {
                    ToolError::InvalidInput(format!(
                        "failed to read UTF-8 file `{}`: {e}",
                        path.display()
                    ))
                })?;
                Ok(Cow::Owned(text))
            }
            Self::Pair { left, right } => {
                Ok(Cow::Owned(format!("{left}\n---FERKIT_SPLIT---\n{right}")))
            }
            Self::RopePair { left, right } => {
                Ok(Cow::Owned(format!("{left}\n---FERKIT_SPLIT---\n{right}")))
            }
        }
    }

    /// Materializes single-pane input as an owned UTF-8 `String`, propagating file I/O errors.
    pub fn try_to_text(&self) -> ToolResult<String> {
        Ok(self.try_borrow_text()?.into_owned())
    }

    /// Materializes single-pane input as raw bytes (supporting binary files without UTF-8 checks).
    pub fn try_to_bytes(&self) -> ToolResult<Vec<u8>> {
        match self {
            Self::Empty => Ok(Vec::new()),
            Self::Text(s) => Ok(s.as_bytes().to_vec()),
            Self::Rope(r) => {
                let mut out = Vec::with_capacity(r.len());
                for chunk in r.chunks() {
                    out.extend_from_slice(chunk.as_bytes());
                }
                Ok(out)
            }
            Self::File(path) => std::fs::read(path).map_err(|e| {
                ToolError::InvalidInput(format!("failed to read file `{}`: {e}", path.display()))
            }),
            Self::Pair { left, right } => {
                let mut out = Vec::with_capacity(left.len() + right.len() + 20);
                out.extend_from_slice(left.as_bytes());
                out.extend_from_slice(b"\n---FERKIT_SPLIT---\n");
                out.extend_from_slice(right.as_bytes());
                Ok(out)
            }
            Self::RopePair { left, right } => {
                let mut out = Vec::with_capacity(left.len() + right.len() + 20);
                for chunk in left.chunks() {
                    out.extend_from_slice(chunk.as_bytes());
                }
                out.extend_from_slice(b"\n---FERKIT_SPLIT---\n");
                for chunk in right.chunks() {
                    out.extend_from_slice(chunk.as_bytes());
                }
                Ok(out)
            }
        }
    }

    /// Borrows single-pane UTF-8 text, falling back to an empty string on I/O errors.
    /// Prefer [`Self::try_borrow_text`] inside tool implementations.
    pub fn borrow_text(&self) -> Cow<'_, str> {
        self.try_borrow_text().unwrap_or(Cow::Borrowed(""))
    }

    /// Materializes single-pane input as an owned UTF-8 `String`, falling back to empty on I/O error.
    pub fn to_text(&self) -> String {
        self.borrow_text().into_owned()
    }

    /// Borrows text directly when already contiguous in memory.
    pub fn as_str_opt(&self) -> Option<&str> {
        match self {
            Self::Empty => Some(""),
            Self::Text(s) => Some(s.as_str()),
            Self::Rope(r) => r.as_str(),
            Self::File(_) | Self::Pair { .. } | Self::RopePair { .. } => None,
        }
    }

    /// Iterates raw byte chunks without allocating an intermediate contiguous buffer.
    ///
    /// For `ToolInput::File`, streams through a 64 KiB `BufReader` so multi-gigabyte
    /// ISO/archive files hash in constant O(1) memory.
    pub fn for_each_chunk(&self, mut f: impl FnMut(&[u8]) -> ToolResult<()>) -> ToolResult<()> {
        match self {
            Self::Empty => Ok(()),
            Self::Text(s) => f(s.as_bytes()),
            Self::Rope(r) => {
                for chunk in r.chunks() {
                    f(chunk.as_bytes())?;
                }
                Ok(())
            }
            Self::File(path) => stream_file_chunks(path, &mut f),
            Self::Pair { left, right } => {
                f(left.as_bytes())?;
                f(b"\n---FERKIT_SPLIT---\n")?;
                f(right.as_bytes())
            }
            Self::RopePair { left, right } => {
                for chunk in left.chunks() {
                    f(chunk.as_bytes())?;
                }
                f(b"\n---FERKIT_SPLIT---\n")?;
                for chunk in right.chunks() {
                    f(chunk.as_bytes())?;
                }
                Ok(())
            }
        }
    }

    /// Builds a `Rope` view, propagating file I/O errors when reading `ToolInput::File`.
    pub fn try_to_rope(&self) -> ToolResult<Rope> {
        match self {
            Self::Rope(r) => Ok(r.clone()),
            Self::Empty => Ok(Rope::new()),
            Self::Text(s) => Ok(Rope::from_str(s)),
            Self::File(path) => {
                let text = std::fs::read_to_string(path).map_err(|e| {
                    ToolError::InvalidInput(format!(
                        "failed to read UTF-8 file `{}`: {e}",
                        path.display()
                    ))
                })?;
                Ok(Rope::from_str(&text))
            }
            Self::Pair { left, .. } => Ok(Rope::from_str(left)),
            Self::RopePair { left, .. } => Ok(left.clone()),
        }
    }

    /// Builds a `Rope` view for O(log N) line metrics on multi-megabyte buffers.
    pub fn to_rope(&self) -> Rope {
        self.try_to_rope().unwrap_or_default()
    }

    /// Borrows or extracts `(left, right)` panes for comparison tools, propagating file errors.
    pub fn try_borrow_pair(&self) -> ToolResult<Option<(Cow<'_, str>, Cow<'_, str>)>> {
        match self {
            Self::Pair { left, right } => Ok(Some((
                Cow::Borrowed(left.as_str()),
                Cow::Borrowed(right.as_str()),
            ))),
            Self::RopePair { left, right } => {
                let l = match left.as_str() {
                    Some(s) => Cow::Borrowed(s),
                    None => Cow::Owned(left.to_string()),
                };
                let r = match right.as_str() {
                    Some(s) => Cow::Borrowed(s),
                    None => Cow::Owned(right.to_string()),
                };
                Ok(Some((l, r)))
            }
            _ => {
                let raw = self.try_borrow_text()?;
                if let Some((l, r)) = raw.split_once("\n---FERKIT_SPLIT---\n") {
                    Ok(Some((Cow::Owned(l.to_owned()), Cow::Owned(r.to_owned()))))
                } else if let Some((l, r)) = raw.split_once("\n===\n") {
                    Ok(Some((Cow::Owned(l.to_owned()), Cow::Owned(r.to_owned()))))
                } else {
                    Ok(None)
                }
            }
        }
    }

    /// Borrows or extracts `(left, right)` panes for comparison tools.
    pub fn borrow_pair(&self) -> Option<(Cow<'_, str>, Cow<'_, str>)> {
        self.try_borrow_pair().ok().flatten()
    }

    /// Extracts owned `(left, right)` strings for comparison tools.
    pub fn as_pair(&self) -> Option<(String, String)> {
        self.borrow_pair()
            .map(|(l, r)| (l.into_owned(), r.into_owned()))
    }
}

fn stream_file_chunks(path: &Path, f: &mut impl FnMut(&[u8]) -> ToolResult<()>) -> ToolResult<()> {
    let file = File::open(path).map_err(|e| {
        ToolError::InvalidInput(format!("failed to open file `{}`: {e}", path.display()))
    })?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| {
            ToolError::Execution(format!("failed reading `{}`: {e}", path.display()))
        })?;
        if n == 0 {
            break;
        }
        f(&buf[..n])?;
    }
    Ok(())
}

/// Output produced by a tool execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolOutput {
    /// Human-readable primary output written to stdout in text mode and shown in GPUI editor.
    pub text: String,
    /// Optional structured JSON payload for `--output json` Agent mode and rich UI panels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub structured: Option<Value>,
}

impl ToolOutput {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            structured: None,
        }
    }

    pub fn with_structured(text: impl Into<String>, structured: Value) -> Self {
        Self {
            text: text.into(),
            structured: Some(structured),
        }
    }

    /// Value emitted in CLI `--output json` mode.
    pub fn to_agent_data(&self) -> Value {
        match &self.structured {
            Some(v) => v.clone(),
            None => Value::String(self.text.clone()),
        }
    }
}

/// Serializable metadata & JSON Schema descriptor for `--describe` and MCP integration.
#[derive(Debug, Clone, Serialize)]
pub struct ToolDescriptor {
    pub id: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    pub category: &'static str,
    pub category_label: &'static str,
    pub accepts_empty_input: bool,
    pub is_two_pane: bool,
    pub aliases: &'static [&'static str],
    pub keywords: &'static [&'static str],
    pub options_schema: Value,
}

/// Unified contract implemented by every atomic tool in `ferkit-core`.
pub trait Tool: Send + Sync {
    /// Canonical kebab-case identifier (e.g., `"json-format"`).
    fn id(&self) -> &'static str;

    /// Human-readable display name (e.g., `"JSON Formatter"`).
    fn name(&self) -> &'static str;

    /// One-line description for CLI `--help`, Cmd+K palette, and MCP tool schema.
    fn summary(&self) -> &'static str;

    /// Sidebar and discovery category.
    fn category(&self) -> ToolCategory;

    /// Returns `true` when the tool produces meaningful output without primary input
    /// (e.g., ID generators, Lorem Ipsum, or current timestamp).
    fn accepts_empty_input(&self) -> bool {
        false
    }

    /// Returns `true` when the tool takes two paired inputs (`left` and `right`),
    /// such as `text-diff`, `json-diff`, `list-compare`, or `json-schema-validate`.
    fn is_two_pane(&self) -> bool {
        false
    }

    /// Optional counterpart tool ID for one-click "Swap & Flip" reversal in desktop UI
    /// (e.g. `base64-encode` <-> `base64-decode`).
    fn inverse_tool_id(&self) -> Option<&'static str> {
        None
    }

    /// Short CLI aliases (e.g., `&["json", "jq"]`).
    fn aliases(&self) -> &'static [&'static str] {
        &[]
    }

    /// Search keywords for GPUI `Cmd+K` fuzzy lookup.
    fn keywords(&self) -> &'static [&'static str] {
        &[]
    }

    /// Evaluates whether a clipboard/input prefix (<= 64 KB) matches this tool.
    fn detect(&self, _sample: &str) -> Confidence {
        Confidence::NONE
    }

    /// Declarative schema of configurable options.
    fn options_schema(&self) -> Vec<OptionSpec> {
        Vec::new()
    }

    /// Executes the tool synchronously or on a background worker thread.
    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput>;

    /// Exports self-describing metadata + JSON Schema for AI Coding Agents & MCP.
    fn descriptor(&self) -> ToolDescriptor {
        let specs = self.options_schema();
        let mut props = serde_json::Map::new();
        for spec in &specs {
            props.insert(spec.key.to_owned(), spec.to_json_schema());
        }
        ToolDescriptor {
            id: self.id(),
            name: self.name(),
            summary: self.summary(),
            category: self.category().slug(),
            category_label: self.category().display_name(),
            accepts_empty_input: self.accepts_empty_input(),
            is_two_pane: self.is_two_pane(),
            aliases: self.aliases(),
            keywords: self.keywords(),
            options_schema: json!({
                "type": "object",
                "properties": props,
                "additionalProperties": false,
            }),
        }
    }
}
