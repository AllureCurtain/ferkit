//! `ferkit-gui` — GPU-accelerated desktop developer toolbox powered by GPUI & GPUI Kit.

#![cfg_attr(not(test), deny(clippy::unwrap_used))]

rust_i18n::i18n!("locales", fallback = "en");

mod app;
mod config;
#[cfg(feature = "frame-bench")]
mod frame_bench;
mod i18n;
mod launch;
#[cfg(feature = "frame-bench")]
mod showcase_capture;
mod theme;
mod views;
mod workspace;

fn init_logging() {
    if std::env::var_os("FERKIT_LOG").is_some() {
        let filter = tracing_subscriber::EnvFilter::try_from_env("FERKIT_LOG")
            .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_writer(std::io::stderr)
            .with_target(false)
            .try_init();
    }
}

fn main() {
    init_logging();
    app::run();
}
