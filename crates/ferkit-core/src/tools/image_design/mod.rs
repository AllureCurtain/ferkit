//! Offline raster editing, image comparison and CSS design tools.

mod colors;
mod compare;
mod css;
mod design;
mod edit;
mod icons;
mod svg;

use crate::ToolRegistry;

/// Registers all image and CSS design tools in `registry`.
pub fn register(registry: &mut ToolRegistry) {
    design::register(registry);
}
