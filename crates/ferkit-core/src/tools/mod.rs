//! Built-in atomic tools registered into `ToolRegistry` (112 tools across 8 categories),
//! grouped by [`crate::tool::ToolCategory`] and gated by optional per-domain Cargo features.

#[cfg(feature = "codec")]
pub mod codec;
#[cfg(feature = "crypto-auth")]
pub mod crypto_auth;
#[cfg(feature = "format-dev")]
pub mod format_dev;
#[cfg(feature = "generate-media")]
pub mod generate_media;
#[cfg(feature = "json-data")]
pub mod json_data;
#[cfg(feature = "network-web")]
pub mod network_web;
#[cfg(feature = "text-diff")]
pub mod text_diff;
#[cfg(feature = "time-schedule")]
pub mod time_schedule;

pub(crate) mod samples;
pub mod util;

use crate::registry::ToolRegistry;

/// Registers the built-in tools enabled by the active Cargo features into `registry`.
///
/// With the default `full` feature set this registers all 112 offline developer tools.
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
    #[cfg(feature = "generate-media")]
    generate_media::register(registry);
    let _ = registry;
}
