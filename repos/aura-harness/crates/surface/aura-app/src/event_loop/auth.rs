//! TUI sign-in: zOS login and logout, linking and unlinking personal
//! plans (Claude, ChatGPT), and `/whoami`.
//!
//! Browser sign-ins wait for the provider's redirect in a background task
//! and report back through [`LinkOutcome`]; paste sign-ins keep the
//! attempt in [`LoopState::pending_link`] until the user enters the code.

use aura_auth::{
    sign_in_notice, AuthError, AuthManager, AuthSummary, LinkMode, LinkStatus, LinkedAccount,
    Owner, PendingLink, ProviderKind,
};
use aura_core_types::{SystemKind, Transaction, TransactionType};
use aura_ui::notice::line::NoticeKind;
use aura_ui::UiCommand;
use tokio::sync::mpsc;
use tracing::warn;

use super::handlers::show_system_message;
use super::LoopState;

/// A background browser sign-in that finished.
pub(crate) type LinkOutcome = (ProviderKind, Result<LinkedAccount, AuthError>);

/// What the active identity can use. A router JWT supplied through the
/// environment counts as a zOS sign-in.
pub fn auth_summary(auth: &AuthManager, router_token: Option<&str>) -> AuthSummary {
    let mut summary = auth.summary();
    if summary.zos_user.is_none() && router_token.is_some() {
        let name =
            aura_config::gateway_env::gateway_var_name(&aura_config::gateway_env::GATEWAY_JWT);
        summary.zos_user = Some(name.unwrap_or("AURA_GATEWAY_JWT").to_string());
    }
    summary
}

async fn send(state: &LoopState<'_>, command: UiCommand) {
    let _ = state.commands.send(command).await;
}

async fn record_auth_change(state: &LoopState<'_>, payload: serde_json::Value) {
    let Ok(bytes) = serde_json::to_vec(&payload) else {
        warn!("Failed to serialize auth change payload");
        return;
    };
    if state.cloud.node_writes(state.active) {
        return;
    }
    let Some(kernel) = state.kernel_for(state.active) else {
        warn!("No open kernel to record the auth change on");
        return;
    };
    let tx = Transaction::new_chained(state.active, TransactionType::System, bytes, None);
    if let Err(e) = kernel.process_direct(tx).await {
        warn!(error = %e, "Failed to record auth change via kernel");
    }
}

/// Re-gate models after a sign-in change, switching to Gate when the
/// current model lost its sign-in. Gate's candidates follow the new
/// sign-ins.
/// The zOS session's token Aura holds in its vault, which Notes' sync
/// signs in with.
pub(super) fn zos_token(state: &LoopState<'_>) -> Option<String> {
    state
        .auth
        .vault()
        .zos_session()
        .map(|session| session.access_token)
}

pub(super) async fn publish_auth(state: &mut LoopState<'_>) {
    super::cloud::on_auth_change(state);
    if let Some(notes) = &state.hub.notes {
        notes.set_sign_in(zos_token(state));
    }
    let summary = auth_summary(
        &state.auth,
        state.agent_loop.config_mut().auth_token.as_deref(),
    );
    state.models.set_auth(summary);
    if let Some(note) = state.models.refresh_plans(state.auth.as_ref()).await {
        show_system_message(state, note).await;
    }
    if state.models.ensure_usable(state.agent_loop.config_mut()) {
        show_system_message(
            state,
            format!(
                "Your model lost its sign-in; switched to {}.",
                state.models.display()
            ),
        )
        .await;
    }
    send(state, state.models.ui_command()).await;
}

fn parse_plan(provider: &str) -> Option<ProviderKind> {
    provider
        .parse::<ProviderKind>()
        .ok()
        .filter(|kind| kind.is_subscription())
}

pub(super) async fn handle_login(state: &mut LoopState<'_>, email: &str, password: &str) {
    send(state, UiCommand::SetStatus("Authenticating...".to_string())).await;
    match state.auth.login_zos(email, password).await {
        Ok(session) => {
            state
                .agent_loop
                .set_auth_token(Some(session.access_token.clone()));
            record_auth_change(
                state,
                serde_json::json!({
                    "system_kind": SystemKind::AuthChange,
                    "action": "login",
                    "provider": ProviderKind::Zos.id(),
                    "display_name": session.display_name,
                    "zid": session.primary_zid,
                }),
            )
            .await;
            send(
                state,
                UiCommand::ShowSuccess(format!(
                    "Logged in as {} ({})",
                    session.display_name, session.primary_zid
                )),
            )
            .await;
            let mut note = "Cloud models unlocked — use /model to switch.".to_string();
            if !state.auth.vault().links_for(&Owner::Local).is_empty() {
                note.push_str(
                    " Plans you linked while signed out stay with this machine's local \
                     profile; run `aura auth move --to-zos` to attach them to this account.",
                );
            }
            show_system_message(state, note).await;
            publish_auth(state).await;
            // Agents the model refused for their sign-in carry on.
            super::recover::signed_in(state).await;
        }
        Err(e) => send(state, UiCommand::ShowError(format!("Login failed: {e}"))).await,
    }
    send(state, UiCommand::Complete).await;
}

pub(super) async fn handle_logout(state: &mut LoopState<'_>) {
    match state.auth.logout_zos().await {
        Ok(previous) => {
            state.agent_loop.set_auth_token(None);
            if let Some(session) = previous {
                record_auth_change(
                    state,
                    serde_json::json!({
                        "system_kind": SystemKind::AuthChange,
                        "action": "logout",
                        "provider": ProviderKind::Zos.id(),
                        "display_name": session.display_name,
                        "zid": session.primary_zid,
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

pub(super) async fn handle_whoami(state: &LoopState<'_>) {
    let mut lines = Vec::new();
    match state.auth.vault().zos_session() {
        Some(session) => lines.push(format!(
            "Logged in as {} (zID: {}, User: {}, Since: {})",
            session.display_name,
            session.primary_zid,
            session.user_id,
            session.created_at.format("%Y-%m-%d %H:%M UTC"),
        )),
        None => lines.push(
            "Not logged in to zOS — local models only. Use /login to unlock cloud models."
                .to_string(),
        ),
    }
    let book = crate::harness::plan_book();
    let now = aura_core_types::time::now_ms() / 1000;
    for kind in state.auth.subscription_kinds() {
        let links = state.auth.links_of(kind);
        if links.is_empty() {
            lines.push(format!(
                "{}: not linked — /login {}",
                kind.label(),
                kind.id()
            ));
        }
        for link in &links {
            let mut line = describe_link(link);
            let status = book.status(&link.id);
            if let Some(usage) = status.and_then(|s| aura_model::plan_pool::usage_text(&s, now)) {
                line.push_str(&format!(" ({usage})"));
            }
            lines.push(line);
        }
    }
    show_system_message(state, lines.join("\n")).await;
}

fn describe_link(link: &LinkedAccount) -> String {
    let account = if link.label.is_empty() {
        String::new()
    } else {
        format!(" as {}", link.label)
    };
    let status = match &link.status {
        LinkStatus::Active if link.plan_enabled => "active".to_string(),
        LinkStatus::Active => "signed in, but the plan is not enabled for this app".to_string(),
        LinkStatus::ReauthRequired { reason } => {
            format!(
                "sign in again with /login {} ({reason})",
                link.provider.id()
            )
        }
    };
    format!("{}: linked{account} — {status}", link.plan_name())
}

pub(super) async fn handle_link(
    state: &mut LoopState<'_>,
    provider: &str,
    paste: bool,
    outcomes: &mpsc::Sender<LinkOutcome>,
) {
    let Some(kind) = parse_plan(provider) else {
        send(
            state,
            UiCommand::ShowWarning(format!("{provider} is not a plan provider")),
        )
        .await;
        send(state, UiCommand::EndLink).await;
        return;
    };
    if let Some(notice) = sign_in_notice(kind) {
        show_system_message(state, notice.to_string()).await;
    }
    let mode = if paste {
        LinkMode::Paste
    } else {
        LinkMode::Browser
    };
    let pending = match state.auth.begin_link(kind, mode).await {
        Ok(pending) => pending,
        Err(e) => {
            send(
                state,
                UiCommand::ShowError(format!("Could not start {} sign-in: {e}", kind.label())),
            )
            .await;
            send(state, UiCommand::EndLink).await;
            return;
        }
    };
    let url = pending.url().to_string();
    let opened = aura_auth::open_browser(&url);
    let how = if opened {
        "Opened in your browser"
    } else {
        "Open this URL"
    };
    if pending.needs_paste() {
        await_pasted_code(state, kind, how, &url, pending).await;
    } else {
        await_browser(state, kind, how, &url, pending, outcomes).await;
    }
}

/// Paste sign-in: show the URL and keep `pending` until the code arrives.
async fn await_pasted_code(
    state: &mut LoopState<'_>,
    kind: ProviderKind,
    how: &str,
    url: &str,
    pending: PendingLink,
) {
    let api_key = if kind == ProviderKind::OpenRouter {
        " (or paste an sk-or- API key)"
    } else {
        ""
    };
    show_system_message(
        state,
        format!(
            "{SIGN_IN}{how} to sign in to {}, then paste the code it shows{api_key}:\n{url}",
            kind.label()
        ),
    )
    .await;
    state.pending_link = Some(pending);
    send(
        state,
        UiCommand::PromptLinkCode {
            provider: kind.label().to_string(),
        },
    )
    .await;
}

/// What a sign-in's notice starts with, so the chat leads it with its
/// label (`aura_ui::notice::line::NoticeKind::SignIn`).
const SIGN_IN: &str = match NoticeKind::SignIn.prefix() {
    Some(prefix) => prefix,
    None => "",
};

fn browser_notice(kind: ProviderKind, how: &str, url: &str, user_code: Option<&str>) -> String {
    match user_code {
        Some(code) => format!(
            "{SIGN_IN}{how} and enter this code to sign in to {}:\n{code}\n{url}\n\
             Waiting for that sign-in to finish.",
            kind.label()
        ),
        None => format!(
            "{SIGN_IN}{how} to sign in to {}:\n{url}\nWaiting for the browser to finish \
             (on another machine? use /login {} paste).",
            kind.label(),
            kind.id()
        ),
    }
}

/// Browser sign-in: show the URL and wait for the redirect in the
/// background, reporting through `outcomes`. A device-code sign-in uses
/// the same wait: the code is on screen and nothing is pasted back.
async fn await_browser(
    state: &mut LoopState<'_>,
    kind: ProviderKind,
    how: &str,
    url: &str,
    pending: PendingLink,
    outcomes: &mpsc::Sender<LinkOutcome>,
) {
    show_system_message(state, browser_notice(kind, how, url, pending.user_code())).await;
    let auth = state.auth.clone();
    let outcomes = outcomes.clone();
    tokio::spawn(async move {
        let result = auth.finish_link(pending, None).await;
        let _ = outcomes.send((kind, result)).await;
    });
}

pub(super) async fn handle_link_code(state: &mut LoopState<'_>, code: &str) {
    let Some(pending) = state.pending_link.take() else {
        send(
            state,
            UiCommand::ShowWarning("No sign-in is waiting for a code".to_string()),
        )
        .await;
        send(state, UiCommand::EndLink).await;
        return;
    };
    let kind = pending.provider();
    let result = state.auth.finish_link(pending, Some(code)).await;
    handle_link_outcome(state, (kind, result)).await;
}

pub(super) async fn handle_link_outcome(state: &mut LoopState<'_>, outcome: LinkOutcome) {
    let (kind, result) = outcome;
    match result {
        Ok(link) => {
            record_auth_change(
                state,
                serde_json::json!({
                    "system_kind": SystemKind::AuthChange,
                    "action": "link",
                    "provider": kind.id(),
                    "account": link.label,
                    "owner": link.owner.to_string(),
                }),
            )
            .await;
            send(
                state,
                UiCommand::ShowSuccess(format!("{} linked", kind.label())),
            )
            .await;
            let note = link_note(state, kind, &link);
            show_system_message(state, note).await;
            publish_auth(state).await;
            super::recover::signed_in(state).await;
        }
        Err(e) => {
            send(
                state,
                UiCommand::ShowError(format!("{} sign-in failed: {e}", kind.label())),
            )
            .await;
        }
    }
    send(state, UiCommand::EndLink).await;
}

/// The chat's note on a new `kind` `link`: the account, how the plan's
/// calls are shared when it has several, and what it unlocks.
fn link_note(state: &LoopState<'_>, kind: ProviderKind, link: &LinkedAccount) -> String {
    let mut note = describe_link(link);
    let accounts = state.auth.links_of(kind).len();
    if accounts > 1 {
        note.push_str(&format!(
            "\n{accounts} {} accounts are linked: each conversation runs on the one with \
             the most usage left, and moves to another when it nears a limit.",
            kind.label()
        ));
    }
    if kind == ProviderKind::OpenRouter {
        note.push_str(
            "\nOpenRouter models are now in /model; they bill your OpenRouter credits, \
             not Aura.",
        );
    } else if link.plan_enabled {
        note.push_str(&format!(
            "\n{} plan models are now in /model; they bill your plan, not Aura.",
            kind.label()
        ));
    }
    note
}

/// `/logout <plan> [account]`: `arg` is the plan's id, then the account
/// (its email or place) when named.
pub(super) async fn handle_unlink(state: &mut LoopState<'_>, arg: &str) {
    let (provider, account) = match arg.trim().split_once(char::is_whitespace) {
        Some((provider, account)) => (provider, Some(account.trim())),
        None => (arg.trim(), None),
    };
    let Some(kind) = parse_plan(provider) else {
        send(
            state,
            UiCommand::ShowWarning(format!("{provider} is not a plan provider")),
        )
        .await;
        return;
    };
    match state.auth.unlink(kind, account).await {
        Ok(Some(link)) => {
            record_auth_change(
                state,
                serde_json::json!({
                    "system_kind": SystemKind::AuthChange,
                    "action": "unlink",
                    "provider": kind.id(),
                    "account": link.label,
                    "owner": link.owner.to_string(),
                }),
            )
            .await;
            let what = match link.label.as_str() {
                "" => kind.label().to_string(),
                label => format!("{} ({label})", kind.label()),
            };
            send(state, UiCommand::ShowSuccess(format!("{what} unlinked"))).await;
            publish_auth(state).await;
        }
        Ok(None) => {
            let warning = match account {
                Some(account) => format!("No {} account matches {account}", kind.label()),
                None => format!("No {} plan is linked", kind.label()),
            };
            send(state, UiCommand::ShowWarning(warning)).await;
        }
        Err(e) => {
            send(
                state,
                UiCommand::ShowError(format!("Failed to unlink {}: {e}", kind.label())),
            )
            .await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_ui::notice::line::NoticeText;

    #[test]
    fn a_sign_in_notice_reads_as_one_sign_in_notice_of_its_lines() {
        let url = "https://claude.ai/oauth/authorize?code=true&client_id=9d1c250a-e61b-44d9";
        for (code, lines) in [(None, 3), (Some("ABCD-1234"), 4)] {
            let text = browser_notice(ProviderKind::Claude, "Opened in your browser", url, code);
            let notice = NoticeText::of(&text);
            assert_eq!(notice.kind, NoticeKind::SignIn, "{text}");
            assert_eq!(notice.lines.len(), lines, "{text}");
            assert!(
                notice.lines[0].starts_with("Opened in your browser"),
                "{text}"
            );
            assert!(notice.lines.iter().any(|line| line == url), "{text}");
        }
    }
}
