use super::FerKitWorkspace;
use crate::i18n::Locale;
use gpui_kit::*;
use semver::Version;
use std::time::Duration;

pub(crate) enum UpdateState {
    Idle,
    Checking,
    Current,
    Available(Version),
    Unavailable,
}

impl UpdateState {
    pub fn label(&self, locale: Locale) -> String {
        match self {
            Self::Idle => locale.ui("check_update").to_owned(),
            Self::Checking => locale.running_status().to_owned(),
            Self::Current => locale.ui("up_to_date").to_owned(),
            Self::Available(v) => format!("{} v{v}", locale.ui("download")),
            Self::Unavailable => locale.ui("retry_update").to_owned(),
        }
    }
}

fn build_update_tls_config() -> ureq::tls::TlsConfig {
    // Intentionally reuse the workspace's `ring` provider (no CMake/C `aws-lc-rs` toolchain).
    #[allow(deprecated)]
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(provider)
        .build()
}

fn build_update_agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .tls_config(build_update_tls_config())
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .user_agent("FerKit")
        .build();
    config.into()
}

/// Only requested explicitly or on startup after opting in. No workspace data is sent.
fn latest_release() -> Result<UpdateState, Box<dyn std::error::Error>> {
    let agent = build_update_agent();
    let mut response = agent
        .get("https://api.github.com/repos/AllureCurtain/ferkit/releases/latest")
        .call()?;
    let status = response.status().as_u16();
    if status == 404 {
        return Ok(UpdateState::Current);
    }
    if status == 403 {
        return Err("HTTP 403 Forbidden (GitHub API rate limit may have been exceeded)".into());
    }
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status} from GitHub Releases API").into());
    }
    #[derive(serde::Deserialize)]
    struct Release {
        tag_name: String,
    }
    let release: Release = response.body_mut().read_json()?;
    let latest = Version::parse(release.tag_name.trim_start_matches('v'))?;
    if latest > Version::parse(env!("CARGO_PKG_VERSION"))? {
        Ok(UpdateState::Available(latest))
    } else {
        Ok(UpdateState::Current)
    }
}

impl FerKitWorkspace {
    pub fn check_release(&mut self, cx: &mut Context<Self>) {
        match &self.update_state {
            UpdateState::Checking => return,
            UpdateState::Available(v) => {
                cx.open_url(&format!(
                    "https://github.com/AllureCurtain/ferkit/releases/tag/v{v}"
                ));
                return;
            }
            _ => {}
        }
        self.update_state = UpdateState::Checking;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async {
                    match latest_release() {
                        Ok(state) => state,
                        Err(err) => {
                            tracing::warn!(?err, "failed to check latest GitHub release");
                            UpdateState::Unavailable
                        }
                    }
                })
                .await;
            let _ = this.update(cx, |ws, cx| {
                ws.update_state = result;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn apply_hotkey(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.hotkey_input.read(cx).value().trim().to_owned();
        if super::io::parse_hotkey_combo(&value).is_some() {
            self.set_global_hotkey_preset(Some(value), window, cx);
        } else {
            self.hotkey_status = super::io::HotkeyStatus::Unavailable(value);
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{build_update_agent, build_update_tls_config};

    #[test]
    fn update_tls_config_injects_ring_crypto_provider_and_builds_agent() {
        let tls = build_update_tls_config();
        assert!(tls.unversioned_rustls_crypto_provider().is_some());
        let _agent = build_update_agent();
    }
}
