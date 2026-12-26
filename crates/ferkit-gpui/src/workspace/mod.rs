//! Main GPUI + GPUI Kit workspace shell wired to `ferkit-core`.
//!
//! Modular layout:
//! - [`state`]: `FerKitWorkspace` state struct, lifecycle and initialization
//! - [`preview_state`]: interactive preview, range selection and option mutation helpers
//! - [`samples`]: curated default inputs for all tools + pipeline composer
//! - [`options`]: per-tab option values, dynamic `Input` / `NumberInput` / `Select` builders, syntax routing
//! - [`tabs`]: multi-tab session isolation, favorites, theme & config persistence
//! - [`execution`]: debounced background execution, cancellation, diff parsing, regex highlights
//! - [`pipeline`]: CyberChef-style visual recipe composer with full tool picker & CLI export
//! - [`io`]: file open/save, drag-and-drop binary/text loading, Swap & Flip, clipboard & global hotkeys

mod actions;
mod data_grid;
mod execution;
pub(crate) mod io;
mod json_tree;
pub(crate) mod options;
pub(crate) mod pipeline;
mod preferences;
mod preview_state;
mod render;
pub(crate) mod samples;
mod state;
mod tabs;

#[cfg(test)]
mod tests;

pub(crate) use state::replace_editor_text;
pub use state::FerKitWorkspace;
