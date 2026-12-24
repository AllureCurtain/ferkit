//! Built-in atomic tools registered into `ToolRegistry`,
//! grouped by [`crate::tool::ToolCategory`] and gated by optional per-domain Cargo features.

#[cfg(feature = "codec")]
pub mod codec;
#[cfg(feature = "crypto-auth")]
pub mod crypto_auth;
#[cfg(feature = "file-docs-core")]
pub mod file_docs;
#[cfg(feature = "format-dev")]
pub mod format_dev;
#[cfg(feature = "generate-media-core")]
pub mod generate_media;
#[cfg(feature = "json-data")]
pub mod json_data;
#[cfg(any(feature = "format-dev", feature = "file-docs-core"))]
pub(crate) mod markdown_shared;
#[cfg(feature = "format-dev")]
pub use format_dev::markdown;
#[cfg(feature = "network-web")]
pub mod network_web;
#[cfg(feature = "text-diff")]
pub mod text_diff;
#[cfg(feature = "time-schedule")]
pub mod time_schedule;

#[cfg(any(feature = "table-data-core", feature = "json-data"))]
mod table;
#[cfg(feature = "table-data-core")]
pub mod table_data;

#[cfg(feature = "image-design")]
pub mod image_design;
#[cfg(any(feature = "image-design", feature = "generate-media-core"))]
mod raster;

pub(crate) mod samples;
pub mod util;

use crate::registry::ToolRegistry;

/// Registers the built-in tools enabled by the active Cargo features into `registry`.
///
/// With the default `full` feature set this registers all offline developer tools.
pub fn register_builtin_tools(registry: &mut ToolRegistry) {
    #[cfg(feature = "json-data")]
    json_data::register(registry);
    #[cfg(feature = "crypto-auth")]
    crypto_auth::register(registry);
    #[cfg(feature = "codec")]
    codec::register(registry);
    #[cfg(feature = "network-web")]
    network_web::register(registry);
    #[cfg(feature = "text-diff")]
    text_diff::register(registry);
    #[cfg(feature = "format-dev")]
    format_dev::register(registry);
    #[cfg(feature = "time-schedule")]
    time_schedule::register(registry);
    #[cfg(feature = "generate-media-core")]
    generate_media::register(registry);
    #[cfg(feature = "table-data-core")]
    table_data::register(registry);
    #[cfg(feature = "image-design")]
    image_design::register(registry);
    #[cfg(feature = "file-docs-core")]
    file_docs::register(registry);
    let _ = registry;
}
