//! Curated sample lookup delegating directly to `Tool::sample_input()` in `ferkit-core`.

use ferkit_core::{ToolRegistry, ToolSample};

use crate::theme::PIPELINE_TARGET_ID;

const PIPELINE_SAMPLE_INPUT: &str =
    "eyJ1c2VyIjoieWFvIiwicm9sZXMiOlsicnVzdCIsImdwdWkiXSwiZnBzIjoxMjB9%0A";

/// Returns the built-in demonstration sample for a tool or the Pipeline Composer.
pub fn sample_input_for_target(registry: &ToolRegistry, target_id: &str) -> Option<ToolSample> {
    if target_id == PIPELINE_TARGET_ID {
        return Some(ToolSample::single(PIPELINE_SAMPLE_INPUT));
    }
    registry.get(target_id).and_then(|tool| tool.sample_input())
}
