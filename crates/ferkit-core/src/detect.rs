//! Sub-5ms heuristic Smart Detection engine on a bounded 64 KB input sample.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde::Serialize;

use crate::error::{ToolError, ToolResult};
use crate::registry::ToolRegistry;
use crate::tool::ToolCategory;

/// Maximum byte prefix inspected during clipboard Smart Detection (64 KiB).
pub const MAX_DETECTION_SAMPLE_BYTES: usize = 64 * 1024;

/// A candidate tool recommendation returned by `SmartDetector`.
#[derive(Debug, Clone, Serialize)]
pub struct DetectionMatch {
    /// Canonical identifier of the matched tool.
    pub tool_id: &'static str,
    /// Human-readable display name of the matched tool.
    pub tool_name: &'static str,
    /// Category that the matched tool belongs to.
    pub category: ToolCategory,
    /// Heuristic confidence score in `[0.0, 1.0]`.
    pub confidence: f32,
}

/// Evaluates clipboard, raw byte, file, or stdin samples and ranks matching tools by confidence.
pub struct SmartDetector;

impl SmartDetector {
    /// Extracts a valid UTF-8 prefix of at most `MAX_DETECTION_SAMPLE_BYTES`.
    #[must_use]
    pub fn sample_prefix(input: &str) -> &str {
        if input.len() <= MAX_DETECTION_SAMPLE_BYTES {
            return input;
        }
        let mut end = MAX_DETECTION_SAMPLE_BYTES;
        while end > 0 && !input.is_char_boundary(end) {
            end -= 1;
        }
        &input[..end]
    }

    /// Runs lightweight heuristics across all registered tools and returns ranked matches.
    #[must_use]
    pub fn detect(registry: &ToolRegistry, input: &str) -> Vec<DetectionMatch> {
        let sample = Self::sample_prefix(input).trim();
        if sample.is_empty() {
            return Vec::new();
        }

        let mut indexed: Vec<(usize, DetectionMatch)> = registry
            .list()
            .iter()
            .enumerate()
            .filter_map(|(idx, tool)| {
                let conf = tool.detect(sample);
                conf.is_match().then(|| {
                    (
                        idx,
                        DetectionMatch {
                            tool_id: tool.id(),
                            tool_name: tool.name(),
                            category: tool.category(),
                            confidence: conf.score(),
                        },
                    )
                })
            })
            .collect();

        indexed.sort_by(|(idx_a, a), (idx_b, b)| {
            b.confidence
                .total_cmp(&a.confidence)
                .then_with(|| idx_a.cmp(idx_b))
        });
        indexed.into_iter().map(|(_, m)| m).collect()
    }

    /// Convenience helper returning the highest-confidence tool match, if any.
    #[must_use]
    pub fn detect_best(registry: &ToolRegistry, input: &str) -> Option<DetectionMatch> {
        Self::detect(registry, input).into_iter().next()
    }

    /// Runs binary and (when valid UTF-8 without NUL) text heuristics on up to 64 KiB of bytes.
    #[must_use]
    pub fn detect_bytes(registry: &ToolRegistry, bytes: &[u8]) -> Vec<DetectionMatch> {
        if bytes.is_empty() {
            return Vec::new();
        }
        let header = &bytes[..bytes.len().min(MAX_DETECTION_SAMPLE_BYTES)];
        let text_sample = if !header.contains(&0) {
            valid_utf8_prefix(header)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        } else {
            None
        };

        let mut indexed: Vec<(usize, DetectionMatch)> = registry
            .list()
            .iter()
            .enumerate()
            .filter_map(|(idx, tool)| {
                let mut best = tool.detect_bytes(header);
                if let Some(sample) = text_sample {
                    let text_conf = tool.detect(sample);
                    if text_conf.score() > best.score() {
                        best = text_conf;
                    }
                }
                best.is_match().then(|| {
                    (
                        idx,
                        DetectionMatch {
                            tool_id: tool.id(),
                            tool_name: tool.name(),
                            category: tool.category(),
                            confidence: best.score(),
                        },
                    )
                })
            })
            .collect();

        indexed.sort_by(|(idx_a, a), (idx_b, b)| {
            b.confidence
                .total_cmp(&a.confidence)
                .then_with(|| idx_a.cmp(idx_b))
        });
        indexed.into_iter().map(|(_, m)| m).collect()
    }

    /// Convenience helper returning the highest-confidence match for raw bytes, if any.
    #[must_use]
    pub fn detect_bytes_best(registry: &ToolRegistry, bytes: &[u8]) -> Option<DetectionMatch> {
        Self::detect_bytes(registry, bytes).into_iter().next()
    }

    /// Reads at most `MAX_DETECTION_SAMPLE_BYTES` (64 KiB) from `path` and runs `detect_bytes`.
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::InvalidInput`] if `path` cannot be opened or read.
    pub fn detect_file(registry: &ToolRegistry, path: &Path) -> ToolResult<Vec<DetectionMatch>> {
        let file = File::open(path).map_err(|e| {
            ToolError::InvalidInput(format!("failed to open file `{}`: {e}", path.display()))
        })?;
        let mut buf = Vec::new();
        file.take(MAX_DETECTION_SAMPLE_BYTES as u64)
            .read_to_end(&mut buf)
            .map_err(|e| {
                ToolError::InvalidInput(format!("failed to read file `{}`: {e}", path.display()))
            })?;
        Ok(Self::detect_bytes(registry, &buf))
    }

    /// Convenience helper returning the highest-confidence match for a file, if any.
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::InvalidInput`] if `path` cannot be opened or read.
    pub fn detect_file_best(
        registry: &ToolRegistry,
        path: &Path,
    ) -> ToolResult<Option<DetectionMatch>> {
        Ok(Self::detect_file(registry, path)?.into_iter().next())
    }
}

/// Returns `Some(&str)` when `bytes` is valid UTF-8, or when only an incomplete trailing
/// multi-byte UTF-8 sequence was truncated at the sample boundary.
fn valid_utf8_prefix(bytes: &[u8]) -> Option<&str> {
    match std::str::from_utf8(bytes) {
        Ok(s) => Some(s),
        Err(err) if err.error_len().is_none() => {
            std::str::from_utf8(&bytes[..err.valid_up_to()]).ok()
        }
        Err(_) => None,
    }
}
