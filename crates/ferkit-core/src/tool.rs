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
use crate::schema::{OptionKind, OptionSpec, OptionValue, ToolOptions};

/// Logical grouping for sidebar navigation and CLI discovery.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCategory {
    /// JSON, YAML, TOML, and structured data format tools.
    JsonData,
    /// Encoders, decoders, and compression utilities.
    Codec,
    /// Cryptography, authentication, hashing, and certificate tools.
    CryptoAuth,
    /// Networking, URL, HTTP, and API utilities.
    NetworkWeb,
    /// Text manipulation, regular expressions, and diff tools.
    TextDiff,
    /// SQL, XML, Markdown, templates, and developer formatters.
    FormatDev,
    /// Timestamps, time zones, and cron scheduling tools.
    TimeSchedule,
    /// Identifiers, QR codes, and synthetic data generators.
    Generator,
    /// Tabular data querying, transformation, and profiling tools.
    TableData,
    /// Image processing, color, and design utilities.
    ImageDesign,
    /// File inspection and document conversion tools.
    FileDocs,
}

impl ToolCategory {
    /// All built-in categories in canonical display order.
    pub const ALL: [Self; 11] = [
        Self::JsonData,
        Self::Codec,
        Self::CryptoAuth,
        Self::NetworkWeb,
        Self::TextDiff,
        Self::FormatDev,
        Self::TimeSchedule,
        Self::Generator,
        Self::TableData,
        Self::ImageDesign,
        Self::FileDocs,
    ];

    /// Returns the kebab-case CLI and serialization slug for this category.
    #[must_use]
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
            Self::TableData => "table-data",
            Self::ImageDesign => "image-design",
            Self::FileDocs => "file-docs",
        }
    }

    /// Resolves a category from a case-insensitive kebab-case slug.
    #[must_use]
    pub fn from_slug(slug: &str) -> Option<Self> {
        let normalized = slug.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|c| c.slug() == normalized)
    }

    /// Returns the human-readable category label for UI navigation.
    #[must_use]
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
            Self::TableData => "Tables & Data Analysis",
            Self::ImageDesign => "Images & Design",
            Self::FileDocs => "Files & Documents",
        }
    }
}

/// Heuristic confidence score in `[0.0, 1.0]` used by Smart Detection.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct Confidence(f32);

impl Confidence {
    /// Zero confidence, indicating no match.
    pub const NONE: Self = Self(0.0);

    /// Creates a confidence score clamped to `[0.0, 1.0]` (`NaN` becomes [`Self::NONE`]).
    #[inline]
    #[must_use]
    pub fn new(score: f32) -> Self {
        if score.is_nan() {
            Self::NONE
        } else {
            Self(score.clamp(0.0, 1.0))
        }
    }

    /// Returns the numeric confidence score in `[0.0, 1.0]`.
    #[inline]
    #[must_use]
    pub fn score(self) -> f32 {
        self.0
    }

    /// Returns `true` when the score meets or exceeds the `0.50` match threshold.
    #[inline]
    #[must_use]
    pub fn is_match(self) -> bool {
        self.0 >= 0.50
    }
}

/// One side of a binary comparison. Files remain lazy until the worker opens them.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub enum BinarySource {
    /// Local filesystem path opened lazily during execution.
    File(PathBuf),
    /// In-memory byte buffer.
    Bytes(Vec<u8>),
}

impl BinarySource {
    /// Builds a binary source from inline text or a base64 `data:` URI.
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::InvalidInput`] if a `data:` URI contains invalid base64.
    pub fn from_inline(text: &str) -> ToolResult<Self> {
        if let Some((_, payload)) = crate::tools::util::strip_data_uri(text.trim()) {
            return crate::tools::util::decode_base64_auto(payload)
                .map(Self::Bytes)
                .map_err(|e| ToolError::InvalidInput(e.to_string()));
        }
        Ok(Self::Bytes(text.as_bytes().to_vec()))
    }
}

/// Input payload accepted by a tool.
///
/// Supports O(1)-cloned `Rope` buffers from GPUI large-text editors, streaming `File` handles
/// for constant-memory hashing of multi-GB binaries, plain strings for CLI pipes,
/// and two-pane `(left, right)` inputs (`Pair` or `RopePair`) for Diff comparison.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub enum ToolInput {
    /// No input payload.
    Empty,
    /// Contiguous UTF-8 text buffer.
    Text(String),
    /// Piece-tree text buffer from the desktop editor.
    Rope(Rope),
    /// Raw in-memory binary payload.
    Bytes(Vec<u8>),
    /// Path to a single local file.
    File(PathBuf),
    /// Ordered list of local file paths.
    MultiFile(Vec<PathBuf>),
    /// Path to a local directory.
    Directory(PathBuf),
    /// A one-shot input. Only the CLI opts in to reading the process stdin.
    Stdin,
    /// Two UTF-8 text panes for comparison tools.
    Pair {
        /// Left or baseline pane text.
        left: String,
        /// Right or modified pane text.
        right: String,
    },
    /// Two binary sources for byte-level comparison tools.
    BinaryPair {
        /// Left or baseline binary source.
        left: BinarySource,
        /// Right or modified binary source.
        right: BinarySource,
    },
    /// Two `Rope` panes for large-text comparison tools.
    RopePair {
        /// Left or baseline pane rope.
        left: Rope,
        /// Right or modified pane rope.
        right: Rope,
    },
}

impl ToolInput {
    /// Wraps a UTF-8 string as [`ToolInput::Text`].
    #[must_use]
    pub fn from_text(text: impl Into<String>) -> Self {
        Self::Text(text.into())
    }

    /// Wraps a `Rope` buffer as [`ToolInput::Rope`].
    #[must_use]
    pub fn from_rope(rope: Rope) -> Self {
        Self::Rope(rope)
    }

    /// Wraps raw bytes as [`ToolInput::Bytes`].
    #[must_use]
    pub fn from_bytes(bytes: impl Into<Vec<u8>>) -> Self {
        Self::Bytes(bytes.into())
    }

    /// Wraps a filesystem path as [`ToolInput::File`].
    #[must_use]
    pub fn from_file(path: impl Into<PathBuf>) -> Self {
        Self::File(path.into())
    }

    /// Wraps multiple file paths as [`ToolInput::MultiFile`].
    #[must_use]
    pub fn from_multi_file(paths: Vec<PathBuf>) -> Self {
        Self::MultiFile(paths)
    }

    /// Wraps a directory path as [`ToolInput::Directory`].
    #[must_use]
    pub fn from_directory(path: impl Into<PathBuf>) -> Self {
        Self::Directory(path.into())
    }

    /// Wraps two UTF-8 strings as [`ToolInput::Pair`].
    #[must_use]
    pub fn from_pair(left: impl Into<String>, right: impl Into<String>) -> Self {
        Self::Pair {
            left: left.into(),
            right: right.into(),
        }
    }

    /// Wraps two `Rope` buffers as [`ToolInput::RopePair`].
    #[must_use]
    pub fn from_rope_pair(left: Rope, right: Rope) -> Self {
        Self::RopePair { left, right }
    }

    /// Borrows single-pane UTF-8 text without allocating whenever contiguous in memory,
    /// returning a proper `ToolError` if reading a `ToolInput::File` or decoding raw bytes fails.
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::InvalidInput`] for invalid UTF-8, unreadable files, multi-file,
    /// directory, or binary-pair payloads, and [`ToolError::Execution`] on stdin I/O failure.
    pub fn try_borrow_text(&self) -> ToolResult<Cow<'_, str>> {
        match self {
            Self::Empty => Ok(Cow::Borrowed("")),
            Self::Text(s) => Ok(Cow::Borrowed(s.as_str())),
            Self::Rope(r) => match r.as_str() {
                Some(s) => Ok(Cow::Borrowed(s)),
                None => Ok(Cow::Owned(r.to_string())),
            },
            Self::Bytes(b) => std::str::from_utf8(b).map(Cow::Borrowed).map_err(|e| {
                ToolError::InvalidInput(format!("input bytes are not valid UTF-8: {e}"))
            }),
            Self::Stdin => String::from_utf8(self.try_to_bytes()?)
                .map(Cow::Owned)
                .map_err(|e| ToolError::InvalidInput(e.to_string())),
            Self::File(path) => {
                let text = std::fs::read_to_string(path).map_err(|e| {
                    ToolError::InvalidInput(format!(
                        "failed to read UTF-8 file `{}`: {e}",
                        path.display()
                    ))
                })?;
                Ok(Cow::Owned(text))
            }
            Self::MultiFile(_) => Err(ToolError::InvalidInput(
                "Expected a single input, received multiple files".into(),
            )),
            Self::Directory(_) => Err(ToolError::InvalidInput(
                "Expected a single input, received a directory".into(),
            )),
            Self::BinaryPair { .. } => Err(ToolError::InvalidInput(
                "Expected a single input, received a binary pair".into(),
            )),
            Self::Pair { left, right } => {
                Ok(Cow::Owned(format!("{left}\n---FERKIT_SPLIT---\n{right}")))
            }
            Self::RopePair { left, right } => {
                Ok(Cow::Owned(format!("{left}\n---FERKIT_SPLIT---\n{right}")))
            }
        }
    }

    /// Materializes single-pane input as an owned UTF-8 `String`, propagating file I/O errors.
    ///
    /// # Errors
    ///
    /// Propagates errors from [`Self::try_borrow_text`].
    pub fn try_to_text(&self) -> ToolResult<String> {
        Ok(self.try_borrow_text()?.into_owned())
    }

    /// Materializes single-pane input as raw bytes (supporting binary files and stdin without
    /// UTF-8 checks).
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::InvalidInput`] if reading a file fails or the payload is a
    /// multi-file, directory, or binary-pair variant, or [`ToolError::Execution`] on stdin I/O
    /// failure.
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
            Self::Bytes(b) => Ok(b.clone()),
            Self::Stdin => {
                let mut data = Vec::new();
                self.for_each_chunk(|chunk| {
                    data.extend_from_slice(chunk);
                    Ok(())
                })?;
                Ok(data)
            }
            Self::File(path) => std::fs::read(path).map_err(|e| {
                ToolError::InvalidInput(format!("failed to read file `{}`: {e}", path.display()))
            }),
            Self::MultiFile(_) => Err(ToolError::InvalidInput(
                "Expected a single input, received multiple files".into(),
            )),
            Self::Directory(_) => Err(ToolError::InvalidInput(
                "Expected a single input, received a directory".into(),
            )),
            Self::BinaryPair { .. } => Err(ToolError::InvalidInput(
                "Expected a single input, received a binary pair".into(),
            )),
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

    /// Borrows text directly when already contiguous in memory.
    #[must_use]
    pub fn as_str_opt(&self) -> Option<&str> {
        match self {
            Self::Empty => Some(""),
            Self::Text(s) => Some(s.as_str()),
            Self::Rope(r) => r.as_str(),
            Self::Bytes(b) => std::str::from_utf8(b).ok(),
            Self::BinaryPair { .. }
            | Self::Stdin
            | Self::File(_)
            | Self::MultiFile(_)
            | Self::Directory(_)
            | Self::Pair { .. }
            | Self::RopePair { .. } => None,
        }
    }

    /// Iterates raw byte chunks without allocating an intermediate contiguous buffer.
    ///
    /// For `ToolInput::File`, streams through a 64 KiB `BufReader` so multi-gigabyte
    /// ISO/archive files hash in constant O(1) memory.
    ///
    /// # Errors
    ///
    /// Returns an error if opening or reading the source fails, the payload is a multi-file,
    /// directory, or binary-pair variant, or the callback `f` returns an error.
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
            Self::Bytes(b) => f(b.as_slice()),
            Self::Stdin => stream_chunks(std::io::stdin().lock(), "stdin", &mut f),
            Self::File(path) => stream_file_chunks(path, &mut f),
            Self::MultiFile(_) => Err(ToolError::InvalidInput(
                "Expected a single input, received multiple files".into(),
            )),
            Self::Directory(_) => Err(ToolError::InvalidInput(
                "Expected a single input, received a directory".into(),
            )),
            Self::BinaryPair { .. } => Err(ToolError::InvalidInput(
                "Expected a single input, received a binary pair".into(),
            )),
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
    ///
    /// # Errors
    ///
    /// Reports the same input and I/O errors as [`Self::try_borrow_text`].
    pub fn try_to_rope(&self) -> ToolResult<Rope> {
        match self {
            Self::Stdin => Ok(Rope::from_str(&self.try_borrow_text()?)),
            Self::Rope(r) => Ok(r.clone()),
            Self::Empty => Ok(Rope::new()),
            Self::Text(s) => Ok(Rope::from_str(s)),
            Self::Bytes(b) => {
                let s = std::str::from_utf8(b).map_err(|e| {
                    ToolError::InvalidInput(format!("input bytes are not valid UTF-8: {e}"))
                })?;
                Ok(Rope::from_str(s))
            }
            Self::File(path) => {
                let text = std::fs::read_to_string(path).map_err(|e| {
                    ToolError::InvalidInput(format!(
                        "failed to read UTF-8 file `{}`: {e}",
                        path.display()
                    ))
                })?;
                Ok(Rope::from_str(&text))
            }
            Self::MultiFile(_) => Err(ToolError::InvalidInput(
                "Cannot convert multiple files to text".into(),
            )),
            Self::Directory(_) => Err(ToolError::InvalidInput(
                "Cannot convert a directory to text".into(),
            )),
            Self::BinaryPair { .. } => Err(ToolError::InvalidInput(
                "Cannot convert a binary pair to text".into(),
            )),
            Self::Pair { left, .. } => Ok(Rope::from_str(left)),
            Self::RopePair { left, .. } => Ok(left.clone()),
        }
    }

    /// Borrows or extracts `(left, right)` panes for comparison tools, propagating file errors.
    ///
    /// Supports both LF (`\n`) and CRLF (`\r\n`) standalone separator lines:
    /// `---FERKIT_SPLIT---`, `===`, and `---` (checked in that order).
    ///
    /// # Errors
    ///
    /// Propagates [`Self::try_borrow_text`] errors when splitting a single source.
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
                if let Some((l, r)) = split_pair_delimiter(&raw) {
                    Ok(Some((Cow::Owned(l.to_owned()), Cow::Owned(r.to_owned()))))
                } else {
                    Ok(None)
                }
            }
        }
    }
}

fn split_pair_delimiter(raw: &str) -> Option<(&str, &str)> {
    const DELIMS: &[&str] = &[
        "\r\n---FERKIT_SPLIT---\r\n",
        "\n---FERKIT_SPLIT---\n",
        "\r\n===\r\n",
        "\n===\n",
        "\r\n---\r\n",
        "\n---\n",
    ];
    for delim in DELIMS {
        if let Some(pair) = raw.split_once(delim) {
            return Some(pair);
        }
    }
    None
}

fn stream_file_chunks(path: &Path, f: &mut impl FnMut(&[u8]) -> ToolResult<()>) -> ToolResult<()> {
    let file = File::open(path).map_err(|e| {
        ToolError::InvalidInput(format!("failed to open file `{}`: {e}", path.display()))
    })?;
    stream_chunks(BufReader::with_capacity(64 * 1024, file), path.display(), f)
}

fn stream_chunks(
    mut reader: impl Read,
    name: impl std::fmt::Display,
    f: &mut impl FnMut(&[u8]) -> ToolResult<()>,
) -> ToolResult<()> {
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| ToolError::Execution(format!("failed reading {name}: {e}")))?;
        if n == 0 {
            break;
        }
        f(&buf[..n])?;
    }
    Ok(())
}

/// Raw binary payload attached to a [`ToolOutput`] (e.g., PNG QR code or stripped image),
/// enabling direct binary file export in CLI (`--out`) and native `ImageContent` in MCP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BinaryOutput {
    /// Raw output bytes.
    pub bytes: Vec<u8>,
    /// MIME media type describing `bytes` (e.g., `"image/png"`).
    pub mime: String,
}

/// Visual preview category advertised by a [`Tool`] for the desktop preview pane.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewKind {
    /// No live visual preview.
    #[default]
    None,
    /// Raster image preview.
    Image,
    /// Scalable Vector Graphics preview.
    Svg,
    /// Color swatch and palette preview.
    Color,
    /// Rendered Markdown preview.
    Markdown,
    /// Rendered HTML preview.
    Html,
}

/// Curated sample input (and optional demo option overrides) owned by a [`Tool`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSample {
    /// Primary or left-pane sample text.
    pub left: Cow<'static, str>,
    /// Secondary or right-pane sample text for two-pane tools.
    pub right: Cow<'static, str>,
    /// Option overrides applied when loading this sample.
    pub options: Vec<(&'static str, OptionValue)>,
}

impl ToolSample {
    /// Creates a single-pane sample with default options.
    #[must_use]
    pub fn single(left: impl Into<Cow<'static, str>>) -> Self {
        Self {
            left: left.into(),
            right: Cow::Borrowed(""),
            options: Vec::new(),
        }
    }

    /// Creates a two-pane sample with default options.
    #[must_use]
    pub fn pair(left: impl Into<Cow<'static, str>>, right: impl Into<Cow<'static, str>>) -> Self {
        Self {
            left: left.into(),
            right: right.into(),
            options: Vec::new(),
        }
    }

    /// Appends a typed option override to this sample.
    #[must_use]
    pub fn with_option(mut self, key: &'static str, value: OptionValue) -> Self {
        self.options.push((key, value));
        self
    }

    /// Appends a string option override to this sample.
    #[must_use]
    pub fn with_str_option(mut self, key: &'static str, value: impl Into<String>) -> Self {
        self.options.push((key, OptionValue::Text(value.into())));
        self
    }
}

/// Output produced by a tool execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolOutput {
    /// Human-readable primary output written to stdout in text mode and shown in GPUI editor.
    pub text: String,
    /// Optional structured JSON payload for `--output json` Agent mode and rich UI panels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub structured: Option<Value>,
    /// Optional raw binary payload (PNG, JPEG, WebP, SVG, etc.) for direct export / MCP
    /// `ImageContent`.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub binary: Option<BinaryOutput>,
    /// Desktop-only rendering of textual output such as CSS. Never exported as an attachment.
    #[serde(skip)]
    pub preview_png: Option<Vec<u8>>,
}

impl ToolOutput {
    /// Creates a plain-text tool output with no structured or binary attachment.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            structured: None,
            binary: None,
            preview_png: None,
        }
    }

    /// Creates a tool output with both human-readable text and a structured JSON payload.
    #[must_use]
    pub fn with_structured(text: impl Into<String>, structured: Value) -> Self {
        Self {
            text: text.into(),
            structured: Some(structured),
            binary: None,
            preview_png: None,
        }
    }

    /// Attaches a raw binary payload and MIME type to this output.
    #[must_use]
    pub fn with_binary(mut self, bytes: Vec<u8>, mime: impl Into<String>) -> Self {
        self.binary = Some(BinaryOutput {
            bytes,
            mime: mime.into(),
        });
        self
    }

    /// Returns raw binary bytes and MIME type if attached directly, or decoded from a
    /// `data:<mime>;base64,...` URI in `self.text`.
    #[must_use]
    pub fn resolved_binary(&self) -> Option<(Cow<'_, [u8]>, Cow<'_, str>)> {
        if let Some(bin) = &self.binary {
            return Some((
                Cow::Borrowed(bin.bytes.as_slice()),
                Cow::Borrowed(bin.mime.as_str()),
            ));
        }
        let trimmed = self.text.trim();
        let rest = trimmed.strip_prefix("data:")?;
        let (meta, payload) = rest.split_once(',')?;
        let mime = meta.split(';').next()?.trim();
        let is_b64 = meta
            .split(';')
            .any(|p| p.trim().eq_ignore_ascii_case("base64"));
        if !is_b64 || mime.is_empty() {
            return None;
        }
        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(payload.trim())
            .ok()?;
        if bytes.is_empty() {
            return None;
        }
        Some((Cow::Owned(bytes), Cow::Borrowed(mime)))
    }

    /// Value emitted in CLI `--output json` mode.
    #[must_use]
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
    /// Canonical kebab-case tool identifier.
    pub id: &'static str,
    /// Human-readable display name.
    pub name: &'static str,
    /// One-line summary of what the tool does.
    pub summary: &'static str,
    /// Kebab-case category slug.
    pub category: &'static str,
    /// Human-readable category display label.
    pub category_label: &'static str,
    /// Whether the tool can execute without primary input.
    pub accepts_empty_input: bool,
    /// Whether the tool operates on paired `(left, right)` inputs.
    pub is_two_pane: bool,
    /// Whether the tool accepts paired binary sources.
    pub accepts_binary_pair: bool,
    /// Whether the tool accepts raw binary input payloads.
    pub accepts_binary_input: bool,
    /// Whether the tool accepts a directory path as input.
    pub accepts_directory: bool,
    /// Whether the tool accepts a multi-file manifest input.
    pub accepts_multi_file_manifest: bool,
    /// Whether the tool streams `stdin` in constant memory.
    pub supports_streaming_stdin: bool,
    /// Whether identical inputs and options always produce identical output.
    pub is_deterministic: bool,
    /// Optional counterpart tool identifier for one-click reversal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inverse_tool_id: Option<&'static str>,
    /// Default visual preview mode advertised by the tool.
    pub preview_kind: PreviewKind,
    /// Optional `(left, right, output)` labels for two-pane tools.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub two_pane_labels: Option<(&'static str, &'static str, &'static str)>,
    /// Short CLI aliases for the tool.
    pub aliases: &'static [&'static str],
    /// Fuzzy-search keywords for command palette discovery.
    pub keywords: &'static [&'static str],
    /// JSON Schema object describing the tool's configurable options.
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

    /// Keep file sources and arbitrary bytes intact for binary comparisons.
    fn accepts_binary_pair(&self) -> bool {
        false
    }

    /// Returns `true` when the tool directly accepts raw binary payloads (`ToolInput::Bytes`/`File`).
    fn accepts_binary_input(&self) -> bool {
        false
    }

    /// Returns `true` when the tool accepts a local directory path as input.
    fn accepts_directory(&self) -> bool {
        false
    }

    /// Returns `true` when the tool accepts a multi-file manifest payload.
    fn accepts_multi_file_manifest(&self) -> bool {
        false
    }

    /// Returns `true` when the tool can stream arbitrarily large `stdin` inputs in O(1) memory.
    fn supports_streaming_stdin(&self) -> bool {
        false
    }

    /// Returns `true` when the tool produces structured diff hunks for native diff rendering.
    fn supports_native_diff(&self) -> bool {
        false
    }

    /// Returns `true` when the tool produces byte/char match ranges for inline highlight overlays.
    fn supports_range_highlights(&self) -> bool {
        false
    }

    /// Returns `true` when the tool produces navigable change jump locations.
    fn supports_change_jump(&self) -> bool {
        false
    }

    /// Returns `true` when the tool produces an interactive JSON tree representation.
    fn supports_json_tree(&self) -> bool {
        false
    }

    /// Returns `true` when the desktop UI should offer a live keyboard-event capture panel.
    fn supports_key_capture(&self) -> bool {
        false
    }

    /// Default English `(left, right, output)` pane labels for two-pane tools.
    ///
    /// UI frontends may override these via locale tables keyed by `self.id()`.
    fn two_pane_labels(&self) -> (&'static str, &'static str, &'static str) {
        ("Left Input", "Right Input", "Output")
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

    /// Evaluates whether a raw binary header prefix (<= 64 KB) matches this tool.
    fn detect_bytes(&self, _header: &[u8]) -> Confidence {
        Confidence::NONE
    }

    /// Declarative schema of configurable options.
    fn options_schema(&self) -> Vec<OptionSpec> {
        Vec::new()
    }

    /// Syntax highlighting language hints `(input_lang, output_lang)` based on active options.
    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, None)
    }

    /// Suggested file extension (without leading dot) when exporting this tool's output.
    ///
    /// By default derives the extension from `syntax_languages(options).1`.
    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match self.syntax_languages(options).1 {
            Some("json") => "json",
            Some("yaml") => "yaml",
            Some("toml") => "toml",
            Some("rust") => "rs",
            Some("typescript") => "ts",
            Some("javascript") => "js",
            Some("python") => "py",
            Some("go") => "go",
            Some("css") => "css",
            Some("bash") => "sh",
            Some("html") => "html",
            Some("markdown") => "md",
            Some("sql") => "sql",
            Some("diff") => "patch",
            _ => "txt",
        }
    }

    /// Declares whether this tool produces live visual preview content for the current options.
    fn preview_kind(&self, _options: &ToolOptions) -> PreviewKind {
        PreviewKind::None
    }

    /// Flips a reversible option in-place (e.g., `mode=encode` <-> `mode=decode` or swapping
    /// reversible `from`/`to` converter options) for one-click desktop "Swap & Flip".
    /// Returns `true` when options were inverted.
    fn invert_options(&self, options: &mut ToolOptions) -> bool {
        let schema = self.options_schema();
        for spec in &schema {
            if matches!(spec.key, "mode" | "direction") {
                if let OptionKind::Select { choices } = &spec.kind {
                    let current = options
                        .get_str(spec.key, spec.default.as_str().unwrap_or(""))
                        .to_owned();
                    let flipped = match current.as_str() {
                        "encode" => Some("decode"),
                        "decode" => Some("encode"),
                        "encrypt" => Some("decrypt"),
                        "decrypt" => Some("encrypt"),
                        "escape" => Some("unescape"),
                        "unescape" => Some("escape"),
                        "pretty" => Some("minify"),
                        "minify" => Some("pretty"),
                        _ => None,
                    };
                    if let Some(next) = flipped {
                        if choices.contains(&next) {
                            options.insert(spec.key, OptionValue::Text(next.to_owned()));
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

    /// Returns `true` when [`Self::invert_options`] would flip an option for the current state.
    fn can_invert_options(&self, options: &ToolOptions) -> bool {
        let mut probe = options.clone();
        self.invert_options(&mut probe)
    }

    /// Built-in demonstration sample (supports single-pane, two-pane, and optional demo options).
    fn sample_input(&self) -> Option<ToolSample> {
        None
    }

    /// Returns `true` when repeated executions with identical inputs & options always produce the
    /// same output (drives MCP `annotations.idempotentHint`).
    fn is_deterministic(&self) -> bool {
        true
    }

    /// Executes the tool synchronously or on a background worker thread.
    ///
    /// # Errors
    ///
    /// Returns [`ToolError`] if the input or options are invalid, execution fails, or `cancel`
    /// is triggered.
    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput>;

    /// Exports self-describing metadata + JSON Schema for AI Coding Agents & MCP.
    fn descriptor(&self) -> ToolDescriptor {
        let specs = self.options_schema();
        let default_opts = ToolOptions::from_defaults(&specs);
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
            accepts_binary_pair: self.accepts_binary_pair(),
            accepts_binary_input: self.accepts_binary_input(),
            accepts_directory: self.accepts_directory(),
            accepts_multi_file_manifest: self.accepts_multi_file_manifest(),
            supports_streaming_stdin: self.supports_streaming_stdin(),
            is_deterministic: self.is_deterministic(),
            inverse_tool_id: self.inverse_tool_id(),
            preview_kind: self.preview_kind(&default_opts),
            two_pane_labels: self.is_two_pane().then(|| self.two_pane_labels()),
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
