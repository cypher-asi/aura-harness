//! The session's side of Profile › Billing (`UiEvent::Billing`): the
//! signed-in user's credits, plan and billing period, credit history and
//! payments, read from z-billing through the gateway with the session's
//! zOS token and answered with `UiCommand::Billing` (`docs/billing.md`).
//!
//! # Invariants
//!
//! * The reads run in a task of their own: a load never holds up the
//!   event loop, and every read has a timeout ([`client`]).
//! * Every request is answered: `Loaded`, `SignedOut` or `Failed`.
//! * The token is only sent to the gateway (`AURA_GATEWAY_URL`), the same
//!   place model calls already go; the app opens no new connection to
//!   z-billing.

pub(crate) mod client;
pub(crate) mod map;
pub(crate) mod wire;

#[cfg(test)]
mod tests;

use super::LoopState;
use aura_ui::events::{BillingRequest, BillingUpdate};
use aura_ui::UiCommand;
use tokio::sync::mpsc;

/// Answer `request` in the background.
pub(super) fn handle(state: &mut LoopState<'_>, request: BillingRequest) {
    let BillingRequest::Load = request;
    let token = state
        .agent_loop
        .config_mut()
        .auth_token
        .clone()
        .filter(|token| !token.trim().is_empty());
    let base = aura_config::gateway_env::gateway_url();
    tokio::spawn(answer(state.commands.clone(), base, token));
}

/// Load the billing from the gateway at `base` with `token` and tell the
/// UI over `commands`.
pub(crate) async fn answer(commands: mpsc::Sender<UiCommand>, base: String, token: Option<String>) {
    let update = load(&base, token).await;
    // A closed channel means the UI is gone; nobody is left to show it.
    let _ = commands.send(UiCommand::Billing(update)).await;
}

/// What the page is told: signed out without a token, else what the
/// gateway gave.
async fn load(base: &str, token: Option<String>) -> BillingUpdate {
    let Some(token) = token else {
        return BillingUpdate::SignedOut;
    };
    match client::Gateway::new(base, token) {
        Ok(gateway) => gateway.load(chrono::Utc::now().timestamp_millis()).await,
        Err(message) => BillingUpdate::Failed { message },
    }
}
