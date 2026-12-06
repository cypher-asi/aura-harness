//! A session whose store's key is in a locked OS keyring: the app is up,
//! says the keyring is locked, and waits for the user's "Unlock keyring"
//! action (`/unlock-keyring`) before it opens the store and the session.
//!
//! # Invariants
//!
//! - Nothing prompts until the user asks: only [`UiEvent::UnlockKeyring`]
//!   shows the OS unlock prompt, through
//!   [`LockedStore::unlock_and_open`], on a blocking thread and the
//!   keyring thread's time limit, never on the async runtime.
//! - No key is made while locked and nothing is written: the store opens
//!   only once its key reads.
//! - The UI's events stay with the receiver: once the store opens, the
//!   session's event loop takes the same receiver, so nothing sent after
//!   the unlock is lost.
//! - A quit, a closed UI or a power stop ends the wait at once.

use super::{open_session, SessionOptions, SessionTask};
use crate::local_store::LockedStore;
use aura_store_db::RocksStore;
use aura_ui::events::{BuildCheck, PowerProgress, PowerStop, StopStage};
use aura_ui::notice::line::NoticeKind;
use aura_ui::{UiCommand, UiEvent};
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

#[cfg(test)]
mod tests;

/// What a keyring notice starts with, so the chat leads it with its
/// label.
const KEYRING: &str = match NoticeKind::Keyring.prefix() {
    Some(prefix) => prefix,
    None => "",
};

/// The status line while the keyring is locked.
const LOCKED_STATUS: &str = "Keyring locked: /unlock-keyring";

/// The session to open once the keyring is unlocked.
pub(super) struct Deferred {
    pub(super) local_api: bool,
    pub(super) args: SessionOptions,
    pub(super) requested_mode: Option<aura_core_modes::AgentMode>,
    pub(super) events: mpsc::Receiver<UiEvent>,
    pub(super) commands: mpsc::Sender<UiCommand>,
}

/// Wait for the unlock of `locked`, then open `session`, in a task of
/// its own; the [`SessionTask`] that ends or finishes it.
pub(super) fn spawn(locked: LockedStore, session: Deferred) -> SessionTask {
    let quit = CancellationToken::new();
    let gate_quit = quit.clone();
    let opening = tokio::spawn(async move {
        let Deferred {
            local_api,
            args,
            requested_mode,
            mut events,
            commands,
        } = session;
        let Some(store) = wait_for_unlock(&locked, &mut events, &commands, &gate_quit).await else {
            return Ok(None);
        };
        let _ = commands.send(UiCommand::SetStatus(String::new())).await;
        match open_session(
            &args,
            requested_mode,
            store,
            events,
            commands.clone(),
            local_api,
        )
        .await
        {
            Ok(running) => Ok(Some(running)),
            Err(e) => {
                let said = format!("Could not open the session after the unlock: {e:#}");
                let _ = commands.send(UiCommand::ShowError(said)).await;
                Err(e)
            }
        }
    });
    SessionTask::gated(quit, opening)
}

/// How an unlock attempt ended.
enum Attempt {
    Opened(Arc<RocksStore>),
    StillLocked,
    Quit,
}

/// Say the keyring is locked, then serve `events` until an unlock opens
/// the store; `None` when the UI quit or went away first.
pub(super) async fn wait_for_unlock(
    locked: &LockedStore,
    events: &mut mpsc::Receiver<UiEvent>,
    commands: &mpsc::Sender<UiCommand>,
    quit: &CancellationToken,
) -> Option<Arc<RocksStore>> {
    announce(locked, commands).await;
    loop {
        let event = tokio::select! {
            () = quit.cancelled() => return None,
            event = events.recv() => event?,
        };
        match event {
            UiEvent::UnlockKeyring => match attempt(locked, commands, quit).await {
                Attempt::Opened(store) => return Some(store),
                Attempt::StillLocked => {}
                Attempt::Quit => return None,
            },
            UiEvent::Quit => return None,
            UiEvent::PowerStop(stop) => {
                stopped(stop, commands).await;
                return None;
            }
            UiEvent::UserMessage { .. } | UiEvent::RunCommand { .. } => {
                let said = "The OS keyring is locked, so your agents are not open yet. \
                            Run /unlock-keyring first.";
                let _ = commands.send(UiCommand::ShowWarning(said.into())).await;
            }
            // Nothing is open to answer anything else yet.
            _ => {}
        }
    }
}

/// The notice and the status line saying the keyring is locked.
async fn announce(locked: &LockedStore, commands: &mpsc::Sender<UiCommand>) {
    notice(
        commands,
        format!(
            "{KEYRING}The OS keyring is locked, so aura can't read the key of its \
             encrypted database yet. Nothing was changed and no new key was made.\n\
             - Run /unlock-keyring (Unlock keyring in the / menu) to show the \
             keyring's unlock prompt; your agents open once it is unlocked.\n\
             - {}",
            locked.reason()
        ),
    )
    .await;
    let _ = commands
        .send(UiCommand::SetStatus(LOCKED_STATUS.to_string()))
        .await;
}

/// Show the unlock prompt and open the store, unless `quit` comes first.
async fn attempt(
    locked: &LockedStore,
    commands: &mpsc::Sender<UiCommand>,
    quit: &CancellationToken,
) -> Attempt {
    notice(
        commands,
        format!("{KEYRING}Showing the OS keyring's unlock prompt…"),
    )
    .await;
    let opened = tokio::select! {
        () = quit.cancelled() => return Attempt::Quit,
        opened = locked.unlock_and_open() => opened,
    };
    match opened {
        Ok(store) => {
            notice(commands, format!("{KEYRING}Unlocked. Opening your agents…")).await;
            Attempt::Opened(store)
        }
        Err(e) if e.is_keyring_locked() => {
            notice(commands, format!("{KEYRING}Still locked: {e}")).await;
            Attempt::StillLocked
        }
        Err(e) => {
            let said = format!("Opening the database after the unlock: {e}");
            let _ = commands.send(UiCommand::ShowError(said)).await;
            Attempt::StillLocked
        }
    }
}

/// A power stop with nothing running: stopped at once, no build checked.
async fn stopped(stop: PowerStop, commands: &mpsc::Sender<UiCommand>) {
    let progress = PowerProgress {
        stop,
        stage: StopStage::Stopped {
            unfinished: 0,
            check: BuildCheck::Skipped,
        },
    };
    let _ = commands.send(UiCommand::PowerProgress(progress)).await;
}

async fn notice(commands: &mpsc::Sender<UiCommand>, content: String) {
    let _ = commands
        .send(crate::event_loop::handlers::system_message(content))
        .await;
}
