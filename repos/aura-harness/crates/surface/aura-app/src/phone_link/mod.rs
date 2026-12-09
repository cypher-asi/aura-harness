//! The phone link: what this app shares with the phone app through
//! aura-api's device relay (`aura-ui-relay`; `docs/native-app.md`).
//!
//! [`attach`] sits between a session and its UI. Every command the
//! session sends the UI passes through a [`Projection`] of what the phone
//! shows (the channels, each with its coordinator's recent timeline, the
//! reply being written and the approvals waiting), and every event the UI
//! sends passes by it too, so an approval answered here leaves the phone.
//! A task publishes the projection as this device's state while it
//! changes, and takes the commands phones leave for it: a message to a
//! channel's coordinator, an approval's answer, a stop.
//!
//! # Invariants
//!
//! - Off unless `AURA_PHONE_LINK` is on ([`enabled`]): the state goes to
//!   aura-api in the clear until the per-org data key exists
//!   (postgres-migration.md, section 6).
//! - The UI sees every command in the order the session sent it, and the
//!   session every event in the order the UI sent it.
//! - The link holds the session's and the UI's senders only weakly, so a
//!   UI that closes, or a session that ends, ends the link too: it never
//!   keeps either side open.
//! - System rows and thinking never leave this device (`chat::entry`).

mod chat;
mod link;
mod projection;

use crate::session::UiSession;
use aura_ui::{UiCommand, UiEvent};
pub use projection::{Applied, Projection};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::mpsc;

/// Turns the phone link on: `1`, `true`, `on` or `yes`.
pub const PHONE_LINK_ENV: &str = "AURA_PHONE_LINK";

/// Events the UI may send ahead of the session, as `session::start` has.
const UI_EVENTS: usize = 100;

/// The projection, shared by the tees and the link.
type Shared = Arc<Mutex<Projection>>;

fn lock(shared: &Shared) -> MutexGuard<'_, Projection> {
    // Every change to the projection is whole by the time it unlocks.
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether [`PHONE_LINK_ENV`] turns the link on.
#[must_use]
pub fn enabled() -> bool {
    std::env::var(PHONE_LINK_ENV).is_ok_and(|value| is_on(&value))
}

fn is_on(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "on" | "yes"
    )
}

/// `session` with the phone link between it and its UI when [`enabled`],
/// else `session` as it is. Must run inside the Tokio runtime.
#[must_use]
pub fn attach(session: UiSession) -> UiSession {
    if !enabled() {
        return session;
    }
    let UiSession {
        events,
        commands,
        task,
        data_dir,
    } = session;
    let shared = Shared::default();
    let (to_ui, ui_commands) = mpsc::channel(crate::session::UI_COMMANDS);
    let (ui_events, from_ui) = mpsc::channel(UI_EVENTS);
    let link = link::Link {
        projection: Arc::clone(&shared),
        events: events.downgrade(),
        to_ui: to_ui.downgrade(),
        data_dir: data_dir.clone(),
    };
    tokio::spawn(tee_commands(commands, to_ui, Arc::clone(&shared)));
    tokio::spawn(tee_events(from_ui, events, shared));
    tokio::spawn(link::run(link));
    UiSession {
        events: ui_events,
        commands: ui_commands,
        task,
        data_dir,
    }
}

/// Pass the session's commands to the UI, taking each into the
/// projection first; ends when either side closes.
async fn tee_commands(
    mut from_session: mpsc::Receiver<UiCommand>,
    to_ui: mpsc::Sender<UiCommand>,
    shared: Shared,
) {
    while let Some(command) = from_session.recv().await {
        lock(&shared).apply(&command);
        if to_ui.send(command).await.is_err() {
            break;
        }
    }
}

/// Pass the UI's events to the session, letting the projection see
/// each; ends when either side closes.
async fn tee_events(
    mut from_ui: mpsc::Receiver<UiEvent>,
    to_session: mpsc::Sender<UiEvent>,
    shared: Shared,
) {
    while let Some(event) = from_ui.recv().await {
        lock(&shared).observe(&event);
        if to_session.send(event).await.is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests;
