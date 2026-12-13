//! `/github` (`UiEvent::Github`): the user's link to Aura's one GitHub
//! App, through aura-api, which holds its key. Connect sends the user to
//! GitHub and waits for the link ([`poll`]); status lists what it
//! reaches; protect makes a branch land only through the merge queue;
//! disconnect forgets the link. Each runs in a task of its own and says
//! how it went in the active agent's chat, as `/cloud setup` does.
//!
//! # Invariants
//!
//! - At most one connect waits: a new one, or a disconnect, aborts it
//!   (`LoopState::github_poll`).
//! - Calls are the user's own, with their zID sign-in ([`api`]); a cloud
//!   hub without one can only read the link, with its grant.
//! - No token is logged or shown.

mod api;
mod notes;
mod poll;
#[cfg(test)]
mod tests;

use super::agent_events::AgentUi;
use super::subagents::lock;
use super::LoopState;
use api::{GithubUser, UserApi};
use aura_engine_cloud::github::RepoRef;
use aura_hub_client::github::ProtectAsk;
use aura_ui::events::{GithubAction, MessageData, MessageRole};
use aura_ui::UiCommand;
use std::path::PathBuf;
use std::sync::Arc;
use tracing::info;

/// The branch `/github protect` protects when none is named.
const DEFAULT_BRANCH: &str = "main";

/// The repository an action is about: the one the UI named (the open
/// channel's project's), else the `origin` of `folder` (the active
/// agent's project).
struct Target {
    repo: Option<String>,
    folder: Option<PathBuf>,
}

impl Target {
    async fn resolve(self) -> Option<RepoRef> {
        if let Some(repo) = self.repo.as_deref().and_then(RepoRef::from_full_name) {
            return Some(repo);
        }
        let folder = self.folder?;
        let url = aura_agent::git::read_only(&folder, &["remote", "get-url", "origin"])
            .await
            .ok()?;
        RepoRef::from_remote(&url)
    }
}

/// Answer `action` in the background, in the active agent's chat.
pub(super) fn handle(state: &mut LoopState<'_>, action: GithubAction) {
    let ui = AgentUi::new(state.commands.clone(), state.active);
    let hub = crate::hub_access::client().filter(|_| state.hub.is_cloud_hub());
    let origin = aura_config::aura_api_env::aura_api_origin();
    let user: Arc<dyn GithubUser> = Arc::new(UserApi::new(&origin, Arc::clone(&state.auth), hub));
    let folder = lock(&state.hub.registry).project_folder(state.active);
    let target = |repo| Target { repo, folder };
    match action {
        GithubAction::Status { repo } => {
            tokio::spawn(status(user, ui, target(repo)));
        }
        GithubAction::Connect { repo } => {
            stop_waiting(state);
            info!("Connecting GitHub through aura-api");
            if !state.hub.is_cloud_hub() {
                tokio::spawn(renew_cloud_hub(Arc::clone(&state.auth), ui.clone()));
            }
            let task = connect(user, ui, target(repo), now_ms());
            state.github_poll = Some(tokio::spawn(task).abort_handle());
        }
        GithubAction::Protect { repo, branch } => {
            let branch = branch.unwrap_or_else(|| DEFAULT_BRANCH.to_string());
            tokio::spawn(protect(user, ui, target(repo), branch));
        }
        GithubAction::Disconnect => {
            stop_waiting(state);
            tokio::spawn(disconnect(user, ui));
        }
    }
}

/// Stop waiting for an earlier connect.
fn stop_waiting(state: &mut LoopState<'_>) {
    if let Some(earlier) = state.github_poll.take() {
        earlier.abort();
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

async fn say(ui: &AgentUi, text: String) {
    ui.send(UiCommand::ShowMessage(MessageData::new(
        MessageRole::System,
        text,
    )))
    .await;
}

/// `/github connect`, it being `started_ms`: the links, then, once the
/// user linked their account in the browser, what it reaches.
async fn connect(user: Arc<dyn GithubUser>, ui: AgentUi, target: Target, started_ms: i64) {
    // The link there was before, so only a new one ends the wait.
    let since = match user.connections().await {
        Ok(connections) => connections.account.map(|account| account.linked_at_ms),
        Err(api::AskError::Api(_)) => Some(started_ms),
        Err(error) => return say(&ui, notes::ask_error(&error, "connect")).await,
    };
    let start = match user.connect().await {
        Ok(start) => start,
        Err(error) => return say(&ui, notes::ask_error(&error, "connect")).await,
    };
    say(&ui, notes::connect_links(&start)).await;
    let repo = target.resolve().await;
    let budget = poll::budget(start.expires_at_ms, now_ms());
    let waited = poll::wait_for_link(user.as_ref(), since, budget).await;
    info!(
        linked = matches!(waited, poll::Waited::Linked(_)),
        "Done waiting for GitHub"
    );
    for line in notes::after_connect(&waited, repo.as_ref()) {
        say(&ui, line).await;
    }
}

/// With `/github connect` on this computer, renew the user's cloud hub's
/// access too, so a hub granted before GitHub went through aura-api pushes
/// as well ([`crate::hub_renew`]). Said only when there is a cloud hub.
async fn renew_cloud_hub(auth: Arc<aura_auth::AuthManager>, ui: AgentUi) {
    use crate::hub_renew::{describe, renew_signed_in, RenewError};
    let renewed = renew_signed_in(&auth).await;
    match &renewed {
        Ok(done) if done.github => say(&ui, notes::CLOUD_HUB_RENEWED.to_string()).await,
        Err(RenewError::NotLive) => say(&ui, describe(&renewed)).await,
        Err(RenewError::NoCloudHub | RenewError::SignedOut) => {}
        Ok(_) | Err(_) => info!(said = %describe(&renewed), "Renewing the cloud hub with GitHub"),
    }
}

/// `/github status`.
async fn status(user: Arc<dyn GithubUser>, ui: AgentUi, target: Target) {
    let note = match user.connections().await {
        Ok(connections) => notes::status(&connections, target.resolve().await.as_ref()),
        Err(error) => notes::ask_error(&error, "status"),
    };
    say(&ui, note).await;
}

/// `/github protect`: `branch` of the target lands only through the queue.
async fn protect(user: Arc<dyn GithubUser>, ui: AgentUi, target: Target, branch: String) {
    let Some(repo) = target.resolve().await else {
        return say(&ui, notes::NO_REPO.to_string()).await;
    };
    let ask = ProtectAsk {
        repo: repo.full_name(),
        branch: branch.clone(),
    };
    let note = match user.protect(&ask).await {
        Ok(protection) => {
            info!(%repo, %branch, created = protection.created, "Protected the branch");
            notes::protected(&protection, &repo, &branch)
        }
        Err(error) => notes::protect_refused(&error, &repo, &branch),
    };
    say(&ui, note).await;
}

/// `/github disconnect`.
async fn disconnect(user: Arc<dyn GithubUser>, ui: AgentUi) {
    let note = match user.disconnect().await {
        Ok(()) => "Disconnected GitHub: Aura no longer mints tokens as your GitHub account. \
                   The App stays installed on GitHub until you uninstall it there."
            .to_string(),
        Err(error) => notes::ask_error(&error, "disconnect"),
    };
    say(&ui, note).await;
}
