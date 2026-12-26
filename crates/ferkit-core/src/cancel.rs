//! Cooperative cancellation token shared across CLI and GPUI background executors.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::error::{ToolError, ToolResult};

/// Lightweight, thread-safe cancellation token backed by an `AtomicBool`.
///
/// Cloning a `CancellationToken` shares the same underlying cancellation state
/// with zero heap allocation overhead.
#[derive(Debug, Clone, Default)]
pub struct CancellationToken {
    cancelled: Arc<AtomicBool>,
}

impl CancellationToken {
    /// Creates a new uncancelled token.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Signals cancellation to all holders of this token.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    /// Returns `true` if cancellation has been requested.
    #[inline]
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    /// Checks whether cancellation has been requested.
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::Cancelled`] if cancellation has been requested.
    #[inline]
    pub fn check(&self) -> ToolResult<()> {
        if self.is_cancelled() {
            Err(ToolError::Cancelled)
        } else {
            Ok(())
        }
    }
}
