//! Sub-5ms heuristic Smart Detection engine on a bounded 64 KB input sample.

use serde::Serialize;

use crate::registry::ToolRegistry;
use crate::tool::ToolCategory;

/// Maximum byte prefix inspected during clipboard Smart Detection (64 KiB).
pub const MAX_DETECTION_SAMPLE_BYTES: usize = 64 * 1024;

/// A candidate tool recommendation returned by `SmartDetector`.
#[derive(Debug, Clone, Serialize)]
pub struct DetectionMatch {
    pub tool_id: &'static str,
    pub tool_name: &'static str,
    pub category: ToolCategory,
    pub confidence: f32,
}

/// Evaluates clipboard or stdin samples and ranks matching tools by confidence.
pub struct SmartDetector;

impl SmartDetector {
    /// Extracts a valid UTF-8 prefix of at most `MAX_DETECTION_SAMPLE_BYTES`.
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
    pub fn detect_best(registry: &ToolRegistry, input: &str) -> Option<DetectionMatch> {
        Self::detect(registry, input).into_iter().next()
    }
}
