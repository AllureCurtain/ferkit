//! Offline table operations. Column selection accepts JSON arrays or comma-separated names.

mod combine;
mod excel;
mod fixed;
#[cfg(feature = "parquet-viewer")]
mod parquet_file;
mod query;
mod rows;
mod stats;
mod table_tool;

use crate::ToolRegistry;

/// Registers all tabular data tools in `registry`.
pub fn register(registry: &mut ToolRegistry) {
    table_tool::register(registry);
}
