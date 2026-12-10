//! `/unlock-keyring` once the session is running: the store opened (its
//! key in a file, or the keyring unlocked at startup), but sign-ins or
//! plan tokens may still sit in a locked OS keyring.
//!
//! The unlock is the one keyring call that shows the OS prompt. It runs
//! on the keyring thread, waited on from a blocking task, so the loop's
//! runtime never waits on a person. Once unlocked, what the vault kept
//! while it was locked is dropped and read again.

use crate::event_loop::handlers::show_system_message;
use crate::event_loop::{auth, recover, LoopState};
use aura_ui::notice::line::NoticeKind;
use aura_ui::UiCommand;

/// What a keyring notice starts with, so the chat leads it with its
/// label.
const KEYRING: &str = match NoticeKind::Keyring.prefix() {
    Some(prefix) => prefix,
    None => "",
};

/// Show the OS keyring's unlock prompt; once unlocked, read the sign-ins
/// again.
pub(super) async fn unlock(state: &mut LoopState<'_>) {
    show_system_message(
        state,
        format!("{KEYRING}Showing the OS keyring's unlock prompt…"),
    )
    .await;
    let unlocked = tokio::task::spawn_blocking(aura_auth::unlock_keyring).await;
    match unlocked {
        Ok(Ok(())) => after_unlock(state).await,
        Ok(Err(e)) => {
            show_system_message(state, format!("{KEYRING}Still locked: {e}")).await;
        }
        Err(e) => {
            let _ = state
                .commands
                .send(UiCommand::ShowError(format!(
                    "The task unlocking the keyring stopped: {e}"
                )))
                .await;
        }
    }
}

/// Drop what was kept while locked, take up the zID session when no
/// token came from the environment, and tell the models and agents.
async fn after_unlock(state: &mut LoopState<'_>) {
    let vault = state.auth.vault().clone();
    let session = tokio::task::spawn_blocking(move || {
        vault.forget_kept();
        vault.zid_session()
    })
    .await
    .ok()
    .flatten();
    auth::sync_router_token(state).await;
    show_system_message(
        state,
        format!("{KEYRING}Unlocked. Sign-ins and plan tokens were read again."),
    )
    .await;
    auth::publish_auth(state).await;
    if session.is_some() {
        recover::signed_in(state).await;
    }
}
