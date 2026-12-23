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

/// Only requested explicitly or on startup after opting in. No workspace data is sent.
fn latest_release() -> Result<UpdateState, Box<dyn std::error::Error>> {
    let response = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("FerKit")
        .build()?
        .get("https://api.github.com/repos/AllureCurtain/ferkit/releases/latest")
        .send()?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(UpdateState::Current);
    }
    #[derive(serde::Deserialize)]
    struct Release {
        tag_name: String,
    }
    let release: Release = response.error_for_status()?.json()?;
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
                .spawn(async { latest_release().unwrap_or(UpdateState::Unavailable) })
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
