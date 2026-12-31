//! UI events for sign-in, subscriptions and billing.

use crate::event_loop::{auth, LoopState};
use aura_ui::UiEvent;
use tokio::sync::mpsc;

/// Sign-in events.
pub(super) async fn handle(
    state: &mut LoopState<'_>,
    event: UiEvent,
    link_outcomes: &mpsc::Sender<auth::LinkOutcome>,
) {
    match event {
        UiEvent::LoginCredentials { email, password } => {
            auth::handle_login(state, &email, &password).await;
        }
        UiEvent::Logout => auth::handle_logout(state).await,
        UiEvent::Whoami => auth::handle_whoami(state).await,
        UiEvent::ShowLogPath => show_log_path(state).await,
        UiEvent::LinkSubscription { provider, paste } => {
            auth::handle_link(state, &provider, paste, link_outcomes).await;
        }
        UiEvent::LinkCode(code) => auth::handle_link_code(state, &code).await,
        UiEvent::Unlink(provider) => auth::handle_unlink(state, &provider).await,
        UiEvent::RefreshPlanUsage(id) => crate::event_loop::plan_usage::refresh(state, id),
        UiEvent::UnlockKeyring => super::keyring::unlock(state).await,
        UiEvent::Billing(request) => crate::event_loop::billing::handle(state, request),
        // The phone link takes it before the session does; it gets here
        // only where none is attached (a hub driven from elsewhere).
        UiEvent::SetPhoneLink(on) => {
            tracing::debug!(on, "No phone link here to turn on or off");
        }
        // `domain_of` routes no other event here.
        _ => {}
    }
}

/// Where the app's log goes, in the chat (`/log`).
async fn show_log_path(state: &LoopState<'_>) {
    let said = match aura_config::AuraHome::resolve() {
        Ok(home) => format!(
            "This app logs to {} (rotated at 10 MiB, the last three kept as .1 to .3).",
            aura_config::app_log_path(&home.path).display()
        ),
        Err(err) => format!("No log: AURA_HOME can't be found ({err})."),
    };
    // The UI gone means nobody is left to tell.
    let _ = state
        .commands
        .send(aura_ui::UiCommand::ShowSuccess(said))
        .await;
}
