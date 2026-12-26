//! # `ferkit-core`
//!
//! Pure-Rust, zero-UI engine powering both the `ferkit` CLI (human pipes + AI Coding Agents / MCP)
//! and the `ferkit-gpui` GPU-accelerated desktop developer toolbox.

#![cfg_attr(not(test), deny(clippy::unwrap_used))]
#![warn(missing_docs)]
#![warn(clippy::must_use_candidate)]
#![warn(clippy::return_self_not_must_use)]
#![warn(clippy::missing_errors_doc)]
#![warn(clippy::wildcard_imports)]

#[cfg(feature = "crypto-auth")]
pub mod airlock;
pub mod cancel;
pub mod detect;
pub mod error;
pub mod pipeline;
pub mod registry;
pub mod schema;
pub mod tool;
pub mod tools;

#[cfg(feature = "crypto-auth")]
pub use airlock::{AirlockOptions, AirlockReplacementMeta, AirlockVault, SealReport, UnsealReport};
pub use cancel::CancellationToken;
pub use detect::{DetectionMatch, SmartDetector};
pub use error::{ToolError, ToolResult};
pub use pipeline::{
    discover_project_recipes, evaluate_assertions, parse_inline_assertion, AssertionResult,
    GateReport, OverrideTarget, Pipeline, PipelineReport, PipelineStep, ProjectRecipe,
    RecipeAssertion, RecipeInputSpec, RecipeOverride, StepCapture, StepTrace,
};
pub use registry::{fuzzy_match_indices, SearchHit, ToolRegistry};
pub use ropey::Rope;
pub use schema::{OptionKind, OptionSpec, OptionValue, OptionWidthHint, ToolOptions};
pub use tool::{
    BinaryOutput, BinarySource, Confidence, PreviewKind, Tool, ToolCategory, ToolDescriptor,
    ToolInput, ToolOutput, ToolSample,
};

/// Number of atomic tools in a full build, excluding MCP-only endpoints.
pub const FULL_TOOL_COUNT: usize = 162;
