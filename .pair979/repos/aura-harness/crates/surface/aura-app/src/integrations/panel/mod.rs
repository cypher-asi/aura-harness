//! The Integrations panel's list, sent at once and filled in as each
//! integration's check comes back.
//!
//! - [`Integrations::panel_now`] builds the list with no IO: each
//!   manifest, its settings and access (in memory), the notes, and the
//!   last [`Check`] kept for it. A row never checked yet is
//!   [`IntegrationState::Checking`](aura_ui::events::IntegrationState).
//! - [`Integrations::check_all`] checks every integration at once, each
//!   in its own task under the registry's time limit, and keeps each
//!   check as it comes back, sending the list again when asked to. One
//!   slow, failing or panicking integration holds up none of the others.
//!
//! ## Invariants
//!
//! - Checks are numbered when they start; a check is kept only when it
//!   started after the one kept, so a slow old check never overwrites a
//!   newer one.
//! - Lists are taken and sent under one lock, so they arrive in the
//!   order they were taken: an older list never lands after a newer one.
//! - The kept checks live as long as the process: a tab opened again
//!   shows the last known states at once.

use super::{read, write, Integrations};
use aura_engine_integrations::{Check, Status};
use aura_ui::events::IntegrationView;
use aura_ui::UiCommand;
use futures_util::stream::{FuturesUnordered, StreamExt};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use tokio::sync::mpsc;
use tracing::warn;

/// What a check that panicked or was cancelled says.
const CHECK_STOPPED: &str = "its check stopped";

/// Each integration's last check, kept between openings of the panel.
#[derive(Default)]
pub(super) struct CheckCache {
    /// By integration id: the number the check started with, and what it
    /// found
    latest: RwLock<HashMap<String, (u64, Check)>>,
    /// The number the last check started with
    started: AtomicU64,
    /// Held while a list is taken and sent
    sending: tokio::sync::Mutex<()>,
}

impl CheckCache {
    /// The next check's number.
    fn start(&self) -> u64 {
        self.started.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Keep `check` of `id`, numbered `seq`, unless a later one is kept.
    fn keep(&self, id: String, seq: u64, check: Check) {
        let mut latest = write(&self.latest);
        if latest.get(&id).is_none_or(|(kept, _)| *kept < seq) {
            latest.insert(id, (seq, check));
        }
    }

    /// The last check kept of `id`.
    pub(super) fn get(&self, id: &str) -> Option<Check> {
        read(&self.latest).get(id).map(|(_, check)| check.clone())
    }
}

impl Integrations {
    /// Every integration as the panel shows it now, from what is known:
    /// no IO, so it can go out the moment the tab opens.
    pub(crate) fn panel_now(&self) -> Vec<IntegrationView> {
        let notes = read(&self.notes).clone();
        let latest = read(&self.checks.latest);
        self.registry
            .list()
            .into_iter()
            .map(|manifest| {
                let id = manifest.id.as_str();
                let check = latest.get(id).map(|(_, check)| check);
                super::ui::view(&self.registry, manifest, check, notes.get(id).cloned())
            })
            .collect()
    }

    /// Send [`Self::panel_now`] to `commands`, in the order lists are
    /// taken.
    pub(crate) async fn send_panel(&self, commands: &mpsc::Sender<UiCommand>) {
        let _in_order = self.checks.sending.lock().await;
        // A closed UI takes no more lists; nothing to do then.
        let _ = commands
            .send(UiCommand::SetIntegrations(self.panel_now()))
            .await;
    }

    /// Check every integration at once, keeping each check as it comes
    /// back and, with `commands`, sending the list after each.
    pub(crate) async fn check_all(&self, commands: Option<&mpsc::Sender<UiCommand>>) {
        let mut running: FuturesUnordered<_> = self
            .registry
            .list()
            .into_iter()
            .map(|manifest| {
                let (id, seq) = (manifest.id.to_string(), self.checks.start());
                let registry = Arc::clone(&self.registry);
                let task = tokio::spawn({
                    let id = id.clone();
                    async move { registry.check(&id).await }
                });
                async move { (id, seq, task.await) }
            })
            .collect();
        while let Some((id, seq, finished)) = running.next().await {
            let check = finished.unwrap_or_else(|why| {
                warn!(integration = %id, %why, "An integration's check stopped");
                Check {
                    status: Status::Misconfigured {
                        why: CHECK_STOPPED.to_string(),
                    },
                    stored: false,
                }
            });
            self.checks.keep(id, seq, check);
            if let Some(commands) = commands {
                self.send_panel(commands).await;
            }
        }
    }

    /// Every integration as the panel shows it, each checked first.
    #[cfg(test)]
    pub(crate) async fn panel(&self) -> Vec<IntegrationView> {
        self.check_all(None).await;
        self.panel_now()
    }
}

#[cfg(test)]
mod tests;
