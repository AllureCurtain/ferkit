//! Document conversion and local file inspection. Inline manifests never resolve paths on disk.

mod archive;
mod directory;
mod document;
mod files;
mod path;
mod pdf;

use crate::ToolRegistry;

/// Registers all file and document tools in `registry`.
pub fn register(registry: &mut ToolRegistry) {
    registry.register(path::PathConvert);
    files::register(registry);
}
