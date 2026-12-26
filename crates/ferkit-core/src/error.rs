//! Unified error types for `ferkit-core`.

use thiserror::Error;

/// Result alias for core tool operations.
pub type ToolResult<T> = Result<T, ToolError>;

/// Errors returned by tools, option validation, or pipeline execution.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum ToolError {
    /// Input text, binary payload, or file path could not be accepted or parsed.
    #[error("invalid input: {0}")]
    InvalidInput(String),

    /// A tool option failed schema validation.
    #[error("invalid option `{key}`: {reason}")]
    InvalidOption {
        /// Option key name that failed validation.
        key: String,
        /// Human-readable reason explaining why the option value was rejected.
        reason: String,
    },

    /// Requested tool identifier or alias was not found in the registry.
    #[error("unknown tool `{0}`")]
    UnknownTool(String),

    /// Execution was cooperatively cancelled via a [`crate::CancellationToken`].
    #[error("operation cancelled")]
    Cancelled,

    /// General runtime failure during tool execution, encryption, or registration.
    #[error("execution failed: {0}")]
    Execution(String),

    /// A step inside a multi-step [`crate::Pipeline`] returned an error.
    #[error("pipeline step #{step} (`{tool}`) failed: {source}")]
    PipelineStep {
        /// 1-based index of the pipeline step that failed.
        step: usize,
        /// Identifier of the tool executed at this step.
        tool: String,
        /// Underlying error returned by the step.
        #[source]
        source: Box<ToolError>,
    },
}

impl ToolError {
    /// Returns `true` if this error (or its wrapped pipeline cause) represents cancellation.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        match self {
            Self::Cancelled => true,
            Self::PipelineStep { source, .. } => source.is_cancelled(),
            _ => false,
        }
    }
}
