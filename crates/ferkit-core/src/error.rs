//! Unified error types for `ferkit-core`.

use thiserror::Error;

/// Result alias for core tool operations.
pub type ToolResult<T> = Result<T, ToolError>;

/// Errors returned by tools, option validation, or pipeline execution.
#[derive(Debug, Error)]
pub enum ToolError {
    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("invalid option `{key}`: {reason}")]
    InvalidOption { key: String, reason: String },

    #[error("unknown tool `{0}`")]
    UnknownTool(String),

    #[error("operation cancelled")]
    Cancelled,

    #[error("execution failed: {0}")]
    Execution(String),

    #[error("pipeline step #{step} (`{tool}`) failed: {source}")]
    PipelineStep {
        step: usize,
        tool: String,
        #[source]
        source: Box<ToolError>,
    },
}

impl ToolError {
    /// Returns `true` if this error (or its wrapped pipeline cause) represents cancellation.
    pub fn is_cancelled(&self) -> bool {
        match self {
            Self::Cancelled => true,
            Self::PipelineStep { source, .. } => source.is_cancelled(),
            _ => false,
        }
    }
}
