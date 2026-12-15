//! The sign-in fix: the way members held on a refused plan sign-in go on,
//! asked for by a coordinator (`refresh_sign_in`) or by the user signing
//! in. Each plan account is asked of its provider (a refused token is
//! renewed), every cloud machine's plan secret set again and its routes
//! sent again when it is awake (at work too), and, once boxd
//! serves them, one held member (the canary) tried; the rest follow in
//! waves once one of its calls works.
//!
//! ## Invariants
//!
//! - The checks and the pushes run off the loop; the loop only starts
//!   them ([`start`]) and lets members go on what they found
//!   ([`pushed`]).
//! - Nobody is let go when no account works, or the secrets couldn't be
//!   set: those members would be refused again. The report names the
//!   accounts only the user's `/login` fixes.

use super::state::{RELEASE_GAP, RELEASE_WAVE};
use super::{now, resume_canary};
use crate::event_loop::coordinator_view::sign_in::{Asker, Busy, Pushed, SignInMsg};
use crate::event_loop::handlers::show_system_message;
use crate::event_loop::subagents::lock;
use crate::event_loop::LoopState;
use aura_auth::{AccountCheck, AccountState};
use aura_engine_cloud::hub::PlanResync;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{info, warn};

/// How long after the secrets are set again before a machine is tried:
/// about how long boxd takes to serve a rotated secret.
const SECRET_SETTLE: Duration = Duration::from_secs(20);

/// Start a fix for `asker`, unless one runs or a coordinator's ran too
/// lately: then `asker` hears why.
pub(crate) async fn start(state: &mut LoopState<'_>, asker: Asker) {
    let desk = &state.hub.coordinated.sign_in;
    if let Err(busy) = desk.begin(Instant::now(), asker.limited()) {
        let why = match busy {
            Busy::Running => {
                "a sign-in fix is under way; held members go on once it is done".to_string()
            }
            Busy::Wait(wait) => format!(
                "a coordinator fixed the sign-in less than 2 minutes ago; try again in {} s",
                wait.as_secs().max(1)
            ),
        };
        answer(state, asker, Err(why)).await;
        return;
    }
    match &asker {
        Asker::Coordinator { by, reason, .. } => {
            info!(%by, reason = reason.as_deref().unwrap_or(""), "A coordinator asked to fix the sign-in");
        }
        Asker::User => info!("Fixing the sign-in of the held members after a sign-in"),
    }
    let auth = Arc::clone(&state.auth);
    let hub = state.cloud.hub();
    let owner = state.auth.owner();
    let back = desk.sender();
    tokio::spawn(async move {
        let accounts = auth.check_plan_accounts().await;
        let machines = match &hub {
            Some(hub) => hub.resync_plans(&owner).await.map_err(|e| e.to_string()),
            None => Ok(PlanResync::default()),
        };
        if machines.as_ref().is_ok_and(|done| done.machines > 0) {
            tokio::time::sleep(SECRET_SETTLE).await;
        }
        let pushed = Pushed {
            asker,
            accounts,
            machines,
        };
        // The loop is gone when this fails: nobody is left to tell.
        let _ = back.send(SignInMsg::Pushed(Box::new(pushed)));
    });
}

/// A message on the sign-in desk.
pub(crate) async fn handle(state: &mut LoopState<'_>, msg: SignInMsg) {
    match msg {
        SignInMsg::Ask(asker) => start(state, asker).await,
        SignInMsg::Pushed(done) => pushed(state, *done).await,
    }
}

/// A fix's checks and pushes are done: let the canary go when they leave
/// a sign-in that works, and tell the asker.
async fn pushed(state: &mut LoopState<'_>, done: Pushed) {
    let Pushed {
        asker,
        accounts,
        machines,
    } = done;
    let refused = refused(&accounts);
    state
        .hub
        .coordinated
        .sign_in
        .end(Instant::now(), refused.clone());
    let mut lines: Vec<String> = accounts.iter().map(account_line).collect();
    let works = accounts.is_empty() || accounts.len() > refused.len();
    match &machines {
        Ok(done) if done.machines > 0 => lines.push(format!(
            "Set the plan secrets of {} machine(s) again; {} awake one(s), at work or idle, got \
             their routes at once, the rest before their next work.",
            done.machines, done.sent_now
        )),
        Ok(_) => {}
        Err(why) => lines.push(format!(
            "Couldn't set the machines' plan secrets again: {why}."
        )),
    }
    let outcome = if !works {
        lines.push(format!(
            "Nobody was let go: only the user's `/login` fixes {}.",
            refused.join(", ")
        ));
        Err(lines.join("\n"))
    } else if machines.is_err() {
        lines.push("Nobody was let go: they would be refused again.".to_string());
        Err(lines.join("\n"))
    } else {
        lines.push(release(state).await);
        if !refused.is_empty() {
            lines.push(format!(
                "Members on {} wait until the user signs in again with `/login`.",
                refused.join(", ")
            ));
        }
        Ok(lines.join("\n"))
    };
    answer(state, asker, outcome).await;
}

/// Let the canary go, if anyone waits for a sign-in. Returns what was done.
async fn release(state: &mut LoopState<'_>) -> String {
    let Some((canary, _, others)) = state.hub.recovery.start_canary(now()) else {
        return "Nobody was waiting for a sign-in.".to_string();
    };
    let name = lock(&state.hub.registry)
        .find(canary)
        .map_or_else(|| canary.to_hex(), |found| found.name.clone());
    resume_canary(state, canary).await;
    if others == 0 {
        return format!("{name}, the one member waiting for a sign-in, goes on now.");
    }
    format!(
        "{name} goes on first; the {others} other member(s) waiting for a sign-in follow, \
         {RELEASE_WAVE} every {} s, once one of its model calls works. Refused again, they keep \
         waiting and their chats say so.",
        RELEASE_GAP.as_secs()
    )
}

/// The accounts whose provider refused them even renewed.
fn refused(accounts: &[AccountCheck]) -> Vec<String> {
    accounts
        .iter()
        .filter(|account| matches!(account.state, AccountState::NeedsSignIn(_)))
        .map(account_name)
        .collect()
}

fn account_name(account: &AccountCheck) -> String {
    format!("{} ({})", account.provider.label(), account.label)
}

fn account_line(account: &AccountCheck) -> String {
    let name = account_name(account);
    match &account.state {
        AccountState::Works => format!("{name}: signed in."),
        AccountState::Refreshed => format!("{name}: its token was refused, renewed and works."),
        AccountState::NeedsSignIn(why) => format!("{name}: refused even renewed ({why})."),
        AccountState::Unchecked(why) => format!("{name}: couldn't be checked ({why})."),
    }
}

/// Tell `asker` how the fix went.
async fn answer(state: &LoopState<'_>, asker: Asker, outcome: Result<String, String>) {
    match asker {
        Asker::Coordinator { reply, .. } => {
            // A coordinator whose call timed out no longer listens.
            let _ = reply.send(outcome);
        }
        Asker::User => match outcome {
            Ok(report) => show_system_message(state, report).await,
            Err(why) => {
                warn!(%why, "The sign-in fix let nobody go");
                show_system_message(state, why).await;
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{account_line, refused};
    use aura_auth::{AccountCheck, AccountState};
    use aura_core_auth::ProviderKind;

    fn account(label: &str, state: AccountState) -> AccountCheck {
        AccountCheck {
            provider: ProviderKind::Claude,
            label: label.to_string(),
            state,
        }
    }

    #[test]
    fn only_accounts_refused_even_renewed_need_the_user() {
        let accounts = [
            account("work", AccountState::Works),
            account("home", AccountState::Refreshed),
            account("old", AccountState::NeedsSignIn("revoked".to_string())),
            account("net", AccountState::Unchecked("timed out".to_string())),
        ];
        assert_eq!(refused(&accounts), vec!["Claude (old)".to_string()]);
        assert_eq!(
            account_line(&accounts[1]),
            "Claude (home): its token was refused, renewed and works."
        );
    }
}
