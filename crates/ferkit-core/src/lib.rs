//! # `ferkit-core`
//!
//! Pure-Rust, zero-UI engine powering both the `ferkit` CLI (human pipes + AI Coding Agents / MCP)
//! and the `ferkit-gpui` GPU-accelerated desktop developer toolbox.

pub mod cancel;
pub mod detect;
pub mod error;
pub mod pipeline;
pub mod registry;
pub mod schema;
pub mod tool;
pub mod tools;

pub use cancel::CancellationToken;
pub use detect::{DetectionMatch, SmartDetector};
pub use error::{ToolError, ToolResult};
pub use pipeline::{Pipeline, PipelineReport, PipelineStep, StepTrace};
pub use registry::ToolRegistry;
pub use ropey::Rope;
pub use schema::{OptionKind, OptionSpec, OptionValue, ToolOptions};
pub use tool::{Confidence, Tool, ToolCategory, ToolDescriptor, ToolInput, ToolOutput};
