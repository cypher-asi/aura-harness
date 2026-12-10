//! Signing in and out of zID, and keeping the agents' token renewed.

use super::{publish_auth, record_auth_change, send};
use crate::event_loop::handlers::show_system_message;
use crate::event_loop::LoopState;
use aura_auth::{Owner, ProviderKind};
use aura_core_types::SystemKind;
use aura_ui::UiCommand;
use tracing::warn;

/// How close to its expiry the agents' zID token is renewed: more than
/// a stall sweep (a minute) apart, so a turn never starts on one that
/// runs out.
const ROUTER_TOKEN_MARGIN_SECS: i64 = 300;

/// Whether the environment (`AURA_GATEWAY_JWT`) gives the agents their
/// token, which a sign-in then leaves alone.
fn token_from_env() -> bool {
    aura_agent::session_bootstrap::load_auth_token().is_some()
}

/// Give the agents the zID access token, renewed when it is close to
/// expiry, unless the environment gives them one. A session zauth ended
/// is a sign-out, said once; one that can't be renewed yet keeps the
/// token the agents have.
pub(in crate::event_loop) async fn sync_router_token(state: &mut LoopState<'_>) {
    if token_from_env() {
        return;
    }
    let token = match state.auth.zid_access_token(ROUTER_TOKEN_MARGIN_SECS).await {
        Ok(token) => token.map(|token| token.to_string()),
        Err(error) if state.auth.vault().zid_session().is_none() => {
            warn!(%error, "The zID session ended");
            state.agent_loop.set_auth_token(None);
            show_system_message(
                state,
                "Your zID sign-in ended; use /login to sign in again.".to_string(),
            )
            .await;
            publish_auth(state).await;
            return;
        }
        Err(error) => {
            warn!(%error, "The zID session could not be renewed yet");
            return;
        }
    };
    if state.agent_loop.config().auth_token != token {
        state.agent_loop.set_auth_token(token);
    }
}

pub(in crate::event_loop) async fn handle_login(
    state: &mut LoopState<'_>,
    email: &str,
    password: &str,
) {
    send(state, UiCommand::SetStatus("Authenticating...".to_string())).await;
    match state.auth.login_zid(email, password).await {
        Ok(session) => {
            if !token_from_env() {
                state
                    .agent_loop
                    .set_auth_token(Some(session.access_token.clone()));
            }
            record_auth_change(
                state,
                serde_json::json!({
                    "system_kind": SystemKind::AuthChange,
                    "action": "login",
                    "provider": ProviderKind::Zid.id(),
                    "display_name": session.email,
                    "identity_id": session.identity_id,
                }),
            )
            .await;
            send(
                state,
                UiCommand::ShowSuccess(format!("Signed in with zID as {}", session.email)),
            )
            .await;
            let mut note = "Signed in with zID — use /model to switch to cloud models.".to_string();
            if !state.auth.vault().links_for(&Owner::Local).is_empty() {
                note.push_str(
                    " Plans you linked while signed out stay with this machine's local \
                     profile; run `aura auth move --to-zid` to attach them to this account.",
                );
            }
            show_system_message(state, note).await;
            publish_auth(state).await;
            // Agents the model refused for their sign-in carry on.
            crate::event_loop::recover::signed_in(state).await;
        }
        Err(e) => send(state, UiCommand::ShowError(format!("Login failed: {e}"))).await,
    }
    send(state, UiCommand::Complete).await;
}

pub(in crate::event_loop) async fn handle_logout(state: &mut LoopState<'_>) {
    match state.auth.logout_zid().await {
        Ok(previous) => {
            if !token_from_env() {
                state.agent_loop.set_auth_token(None);
            }
            if let Some(session) = previous {
                record_auth_change(
                    state,
                    serde_json::json!({
                        "system_kind": SystemKind::AuthChange,
                        "action": "logout",
                        "provider": ProviderKind::Zid.id(),
                        "display_name": session.email,
                        "identity_id": session.identity_id,
                    }),
                )
                .await;
            }
            send(state, UiCommand::ShowSuccess("Logged out".to_string())).await;
            publish_auth(state).await;
        }
        Err(e) => {
            send(
                state,
                UiCommand::ShowError(format!("Failed to clear credentials: {e}")),
            )
            .await;
        }
    }
}
