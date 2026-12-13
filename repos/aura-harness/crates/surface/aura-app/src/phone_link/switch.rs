//! The phone link's switch: whether this app shares with the user's
//! phone now (Settings › Account › Share with my phone).
//!
//! # Invariants
//!
//! - Off unless turned on: by the user, whose choice is kept in the data
//!   directory ([`SETTING_FILE`]) across restarts, or by
//!   [`PHONE_LINK_ENV`](super::PHONE_LINK_ENV), which decides how each
//!   start begins when it is set (for dev and CI). Turning it on sends
//!   the channels' recent chat to aura-api, in the clear until the
//!   per-org data key exists.
//! - The UI is told the state at the start and after every change
//!   (`UiCommand::SetPhoneLink`), never sooner than the link sees it.
//! - The switch holds the UI's sender only weakly, so it never keeps the
//!   UI's commands open after the session ended.

use aura_ui::UiCommand;
use std::path::{Path, PathBuf};
use tokio::sync::{mpsc, watch};

/// The file in the data directory that keeps the user's choice: `on` or
/// `off`.
pub(super) const SETTING_FILE: &str = "phone-link";

/// The switch as the events tee holds it.
pub(super) struct Switch {
    /// Where the choice is kept
    file: PathBuf,
    /// [`super::PHONE_LINK_ENV`] as the app started with it
    env: Option<String>,
    /// What the link's task waits on
    state: watch::Sender<bool>,
    /// The UI, told every change
    to_ui: mpsc::WeakSender<UiCommand>,
}

impl Switch {
    /// The switch of the data directory `data_dir`, off until
    /// [`Self::start`], and what the link watches it with.
    pub(super) fn new(
        data_dir: &Path,
        env: Option<String>,
        to_ui: mpsc::WeakSender<UiCommand>,
    ) -> (Self, watch::Receiver<bool>) {
        let (state, watched) = watch::channel(false);
        let switch = Self {
            file: data_dir.join(SETTING_FILE),
            env,
            state,
            to_ui,
        };
        (switch, watched)
    }

    /// Turn to the state this start begins in ([`starting_state`]) and
    /// tell the UI.
    pub(super) async fn start(&self) {
        let saved = tokio::fs::read_to_string(&self.file).await.ok();
        let on = starting_state(self.env.as_deref(), saved.as_deref());
        if on {
            tracing::info!("The phone link is on");
        }
        self.state.send_replace(on);
        self.tell_ui(UiCommand::SetPhoneLink(on)).await;
    }

    /// Turn the link `on` or off at the user's word, keeping the choice
    /// for the next start, and tell the UI.
    pub(super) async fn set(&self, on: bool) {
        tracing::info!(on, "The phone link was switched");
        self.state.send_replace(on);
        if let Err(error) = tokio::fs::write(&self.file, if on { "on\n" } else { "off\n" }).await {
            let warning = format!(
                "The phone link is {} for now, but the choice couldn't be kept in {}: {error}",
                if on { "on" } else { "off" },
                self.file.display()
            );
            self.tell_ui(UiCommand::ShowWarning(warning)).await;
        }
        self.tell_ui(UiCommand::SetPhoneLink(on)).await;
    }

    async fn tell_ui(&self, command: UiCommand) {
        if let Some(to_ui) = self.to_ui.upgrade() {
            // A UI gone has nobody left to tell.
            let _ = to_ui.send(command).await;
        }
    }
}

/// Whether the link starts on: as the environment variable says when it
/// is set (and not blank), else as the user last chose, else off.
pub(super) fn starting_state(env: Option<&str>, saved: Option<&str>) -> bool {
    match env.filter(|value| !value.trim().is_empty()) {
        Some(value) => super::is_on(value),
        None => saved.is_some_and(super::is_on),
    }
}

#[cfg(test)]
mod tests;
