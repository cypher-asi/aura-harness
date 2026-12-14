//! Keeping an agent at its work through trouble it can get past: a model
//! that refused its sign-in, a model out of reach for a while, a cloud
//! machine that failed to start.
//!
//! Such an agent is held ([`Recovery`]) instead of failed: its owed
//! reports stay owed (its inbox is parked, so the stall sweep leaves it
//! be), its queue is kept and waits, and its chat and rows say why.
//! [`tick`], once a minute and whenever a sign-in works again, lets go
//! of the holds that are due:
//!
//! - a sign-in pause, once any model call works again, the user signs
//!   in or the plan's tokens are renewed ([`renewal`]), and its cooldown
//!   is over: the agent is asked to carry on; with
//!   nothing to clear it, one paused agent at a time is tried every
//!   15 minutes or so;
//! - a plan or credit limit, at the reset its error names, else once any
//!   model call works again or after 30 minutes, as a probe; either way
//!   on a sign-in: asked to carry on;
//! - a turn that failed on transient trouble while it owed a report,
//!   after 1, 2 then 4 minutes, then every 30 minutes for 6 hours: asked
//!   to carry on;
//! - a cloud start, after 1, 2 then 4 minutes for its machine's failure,
//!   or every 10 minutes, 6 times, for its project's (a fix may land
//!   meanwhile), then every 30 minutes for 6 hours: started again;
//! - a cloud start the cloud build failed (too old, or not starting on
//!   the machines), once that build changes, rebuilt by the hub or by
//!   hand: started again.
//! - A fleet access or ZID refusal has no deadline. Only Retry lets it go.
//!
//! Past a cap the agent fails as it did before. Trouble no pause or retry
//! fixes ([`Trouble`] is `None`) fails at once. Work the user sends a
//! held agent normally lets it go at once ([`release`]).
//!
//! Holds come due in waves of [`state::RELEASE_WAVE`],
//! [`state::RELEASE_GAP`] apart, so a sign-in that works again doesn't
//! start every held member at once. The sign-in fix ([`resync`]) lets
//! one member waiting for a sign-in go first, and the others once one of
//! its calls works.

pub(crate) mod account;
mod renewal;
pub(crate) mod resync;
mod state;
mod trouble;

pub(crate) use renewal::Renewal;
pub(crate) use state::{reset_in, Recovery};
pub(crate) use trouble::{names_a_spent_limit, Trouble};

use super::agent_events::AgentUi;
use super::delivery::deliver;
use super::steering::SteerSource;
use super::LoopState;
use aura_core_types::AgentId;
use aura_ui::UiCommand;
use state::Hold;
use tracing::{info, warn};

/// How a turn went, for recovery: the trouble it ended on, and whether a
/// model call worked.
#[derive(Debug, Clone, Default)]
pub(crate) struct TurnHealth {
    /// What went wrong that a pause or a retry may get past
    pub trouble: Option<Trouble>,
    /// The turn's model calls worked: it ended without a model error
    pub model_worked: bool,
    /// The model error the turn ended on, if any
    pub llm_error: Option<String>,
}

/// Whether the sign-in trouble `why` is the provider refusing the access
/// token itself (revoked, expired or invalid), which a refresh replaces;
/// not a plan or permission refusal.
fn refused_token(why: &str) -> bool {
    let why = why.to_ascii_lowercase();
    why.contains("401")
        || why.contains("revoked")
        || why.contains("invalid bearer")
        || why.contains("token has expired")
}

fn now() -> u64 {
    aura_core_types::time::now_ms()
}

/// `agent`'s turn ended on `trouble`: hold it, rather than fail it, when
/// a pause or a retry may get it past. Returns whether it is held.
pub(crate) async fn hold_turn(state: &LoopState<'_>, agent: AgentId, trouble: &Trouble) -> bool {
    let (hub, now) = (&state.hub, now());
    let note = match trouble {
        Trouble::SignIn(why) => {
            warn!(%agent, %why, "The model refused the sign-in; waiting for one that works");
            // Find which token was refused, refresh only that, and pass
            // the tokens to the cloud machines: refreshing a working token
            // would revoke the one every other machine holds.
            renewal::refused(state, refused_token(why));
            hub.recovery.pause_for_sign_in(agent, why, now);
            account::sign_in_note(why)
        }
        // A turn owing nothing has nobody waiting on it: it fails as before,
        // but its channel still hears the account is spent.
        Trouble::PlanLimit(why) if hub.inbox.owed_by(agent) == 0 => {
            let stopped = super::coordinator_view::plan_holds::Stopped {
                member: agent,
                why,
                owes: false,
            };
            super::coordinator_view::plan_holds::note(state, stopped).await;
            return false;
        }
        Trouble::PlanLimit(why) => {
            warn!(%agent, %why, "A plan or credit limit stopped the turn; its work waits");
            hub.recovery.pause_for_plan(agent, why, now);
            plan_note(why)
        }
        Trouble::Transient(_) if hub.inbox.owed_by(agent) == 0 => return false,
        Trouble::Transient(why) => match hub.recovery.hold_turn(agent, why, now) {
            Some((attempt, wait)) => {
                warn!(%agent, %why, attempt, "A turn failed on transient trouble; retrying");
                let note = retry_note(why, attempt, wait);
                hub.status.fail(agent, &note);
                note
            }
            None => return false,
        },
    };
    hub.inbox.park(agent);
    super::coordinator_view::troubles::note_hold(state, agent, trouble).await;
    AgentUi::new(state.commands.clone(), agent)
        .send(UiCommand::ShowWarning(note))
        .await;
    super::agents::send_agent_list(state).await;
    true
}

/// `agent`'s cloud start failed because of `why`, its project's doing
/// when `blocked`: hold it for a retry, its work kept. Returns whether it
/// is held, with what its chat and row say; past the cap it is not, and
/// fails as before.
pub(crate) fn hold_start(
    state: &LoopState<'_>,
    agent: AgentId,
    why: &str,
    blocked: bool,
) -> Option<String> {
    let (attempt, wait) = state.hub.recovery.hold_start(agent, why, blocked, now())?;
    warn!(%agent, %why, attempt, blocked, "A cloud start failed; retrying");
    state.hub.inbox.park(agent);
    let cap = state::SLOW_RETRIES
        + if blocked {
            state::MAX_BLOCKED_START_RETRIES
        } else {
            state::MAX_START_RETRIES
        };
    Some(format!(
        "Retrying the start in {} (try {attempt} of {cap}); its work waits.",
        minutes(wait)
    ))
}

/// Keep the assignment parked without scheduling or spending a retry.
pub(crate) fn hold_for_manual_start(state: &LoopState<'_>, agent: AgentId, why: &str) -> String {
    state.hub.recovery.hold_for_manual_start(agent, why);
    state.hub.inbox.park(agent);
    warn!(%agent, %why, "Cloud start waiting for manual retry");
    "Its work is queued. Choose Retry when cloud access is restored.".to_string()
}

/// `agent`'s cloud start failed because of the cloud build (`why`): hold
/// it, its work kept, until that build changes. Returns what its chat
/// and row say of the wait; `rebuild_log` is where the hub's rebuild of
/// the build writes, while one runs.
pub(crate) fn hold_for_cloud_binary(
    state: &LoopState<'_>,
    agent: AgentId,
    why: &str,
    rebuild_log: Option<&std::path::Path>,
) -> String {
    state.hub.recovery.hold_for_cloud_binary(agent, why);
    warn!(%agent, %why, "A cloud start failed for the cloud binary; waiting for it to change");
    state.hub.inbox.park(agent);
    match rebuild_log {
        Some(log) => format!(
            "Aura is rebuilding the cloud binary now (log: {}); it starts by itself once that \
             is installed, and its work waits.",
            log.display()
        ),
        None => "It starts by itself once the cloud binary changes; its work waits.".to_string(),
    }
}

/// A model call of `agent` worked: every agent waiting for a sign-in may
/// go on, and does once its cooldown is over. A later hold of `agent`
/// is news to its channel again.
pub(crate) async fn model_worked(state: &mut LoopState<'_>, agent: AgentId) {
    state.hub.recovery.worked(agent);
    state.hub.coordinated.troubles.cleared(agent);
    super::coordinator_view::plan_holds::worked(&state.hub, agent);
    tick(state).await;
}

/// `agent`'s cloud start worked.
pub(crate) fn started(state: &LoopState<'_>, agent: AgentId) {
    state.hub.recovery.started(agent);
}

/// The user signed in or linked an account: every agent held on a plan
/// limit may go on, and so may every agent waiting for a sign-in. With
/// cloud machines, those go through the sign-in fix ([`resync`]): the
/// machines get the new token first, then one tries it before the rest.
pub(crate) async fn signed_in(state: &mut LoopState<'_>) {
    if state.cloud.hub().is_some() && state.hub.recovery.sign_in_waits() > 0 {
        state.hub.recovery.linked_plans();
        resync::start(state, super::coordinator_view::sign_in::Asker::User).await;
    } else {
        state.hub.recovery.signed_in();
    }
    tick(state).await;
}

/// The next wave of held members is due: let it go.
pub(crate) async fn wave_due(state: &mut LoopState<'_>) {
    if state.hub.recovery.take_wave_due() {
        tick(state).await;
    }
}

/// Let go of the holds due now.
pub(crate) async fn tick(state: &mut LoopState<'_>) {
    tick_at(state, now()).await;
}

/// Let go of the holds due at `now`, a wave of them at most: ask each
/// held turn to carry on, and start each held cloud start again, those
/// waiting for the cloud build once it changed. More due wait for the
/// next wave, [`state::RELEASE_GAP`] later.
pub(crate) async fn tick_at(state: &mut LoopState<'_>, now: u64) {
    renewal::check(state).await;
    super::coordinator_view::plan_holds::reset_due(&state.hub, now);
    if state.hub.recovery.waits_for_cloud_binary() {
        if let Some(hub) = state.cloud.hub() {
            if hub.cloud_binary_changed().await {
                info!("The cloud binary changed; starting the members waiting for it");
                state.hub.recovery.cloud_binary_changed();
            }
        }
    }
    let wave = state.hub.recovery.wave();
    let (due, more) = state.hub.recovery.take_wave(now, wave);
    if more {
        state.hub.recovery.wave_after(state::RELEASE_GAP);
    }
    for (agent, hold) in due {
        let live = super::subagents::lock(&state.hub.registry)
            .find(agent)
            .is_some_and(|found| !found.archived && !found.removed);
        state.hub.inbox.unpark(agent);
        if !live {
            continue;
        }
        if hold.is_probe() {
            info!(%agent, ?hold, "Probing a pause nothing ended");
        }
        match hold {
            Hold::SignIn { cleared: false, .. } => resume(state, agent, SIGN_IN_PROBE).await,
            Hold::SignIn { .. } => resume(state, agent, SIGNED_IN).await,
            Hold::PlanLimit { cleared, until, .. } => {
                let opening = match (cleared, until) {
                    (true, _) => PLAN_ROOM,
                    (false, None) => PLAN_PROBE,
                    (false, Some(_)) => PLAN_RESET,
                };
                resume(state, agent, opening).await;
            }
            Hold::Turn { why, .. } => resume(state, agent, &after_error(&why)).await,
            Hold::Start { .. } | Hold::CloudBinary { .. } => {
                info!(%agent, "Retrying a cloud start");
                super::cloud::retry_start(state, agent).await;
            }
        }
    }
}

/// Let `agent`'s hold go now, its channel's coordinator having asked: a
/// held turn is asked to carry on, a held cloud start runs again. Returns
/// whether it was held.
pub(crate) async fn retry_now(state: &mut LoopState<'_>, agent: AgentId) -> bool {
    retry_now_for(state, agent, Retrier::Coordinator).await
}

/// Who let a hold go early, which the prompt that carries the agent on
/// opens with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Retrier {
    /// Its channel's coordinator, with `manage_members`
    Coordinator,
    /// The user, from the agent's menu
    User,
}

impl Retrier {
    /// The opening of the prompt that carries the agent on.
    const fn opening(self) -> &'static str {
        match self {
            Self::Coordinator => "Your channel's coordinator asked you to try again now.",
            Self::User => "The user asked you to try again now.",
        }
    }
}

/// [`retry_now`] at the ask of `by`.
pub(crate) async fn retry_now_for(state: &mut LoopState<'_>, agent: AgentId, by: Retrier) -> bool {
    let Some(hold) = state.hub.recovery.release(agent) else {
        return false;
    };
    info!(%agent, ?hold, ?by, "Retrying a held agent now");
    state.hub.inbox.unpark(agent);
    match hold {
        Hold::Start { due: None, .. } if !state.cloud.is_cloud(agent) => {
            super::cloud::start_in_cloud(state, agent, super::cloud::StartCause::Manual).await;
        }
        Hold::Start { .. } | Hold::CloudBinary { .. } => {
            super::cloud::retry_start(state, agent).await;
        }
        _ => resume(state, agent, by.opening()).await,
    }
    true
}

/// Let `agent` go at once, the user having sent it work: its inbox and
/// row as if it had not been held.
pub(crate) fn release(state: &LoopState<'_>, agent: AgentId) {
    if let Some(hold) = state.hub.recovery.release(agent) {
        info!(%agent, ?hold, "The user sent a held agent work; letting it go");
        state.hub.inbox.unpark(agent);
        if !matches!(hold, Hold::SignIn { .. }) {
            state.hub.status.clear(agent);
        }
    }
}

/// Let `agent`, the canary of a sign-in fix whose hold was taken, carry
/// on: its sign-in should work again.
pub(crate) async fn resume_canary(state: &mut LoopState<'_>, agent: AgentId) {
    info!(%agent, "Trying the sign-in fix on one member first");
    state.hub.inbox.unpark(agent);
    state.hub.coordinated.troubles.cleared(agent);
    resume(state, agent, SIGNED_IN).await;
}

/// Ask `agent` to carry on, `opening` saying why, naming what it owes.
async fn resume(state: &mut LoopState<'_>, agent: AgentId, opening: &str) {
    info!(%agent, "Asking a held agent to carry on");
    state.hub.status.clear(agent);
    let asks = state
        .hub
        .inbox
        .owing()
        .into_iter()
        .find(|(owing, _)| *owing == agent)
        .map(|(_, asks)| asks)
        .unwrap_or_default();
    super::agents::send_agent_list(state).await;
    deliver(
        state,
        agent,
        SteerSource::Harness,
        carry_on(opening, &asks),
        false,
    )
    .await;
}

/// The opening of the prompt resuming an agent whose sign-in works again.
const SIGNED_IN: &str = "Your model sign-in works again.";

/// The opening of the prompt resuming an agent held on a plan limit once
/// a model call worked or an account was linked, either of which may
/// mean room.
const PLAN_ROOM: &str = "The plan limit that stopped you may have room again.";

/// The opening of the prompt resuming an agent held until the reset its
/// plan limit named.
const PLAN_RESET: &str = "The plan limit that stopped you has reset.";

/// The opening of the prompt trying an agent whose sign-in was refused,
/// nothing having shown it works again.
const SIGN_IN_PROBE: &str = "Trying your model sign-in again: it was refused a while ago.";

/// The opening of the prompt trying an agent held on a plan limit that
/// named no reset, nothing having shown it has room.
const PLAN_PROBE: &str = "Trying again in case the plan limit that stopped you has room now.";

/// What a chat says while its agent waits out a plan or credit limit.
fn plan_note(why: &str) -> String {
    let until = plan_wait_until(why);
    let resets = reset_in(why).is_some();
    let (why, accounts) = account::held_accounts(why);
    let why = account::plain_error(&why);
    let on = if accounts.is_empty() {
        format!(" ({}: the error doesn't name it)", account::UNKNOWN_ACCOUNT)
    } else {
        format!(" of {}", account::account_text(&accounts))
    };
    let retried = if resets {
        "It is not retried until then."
    } else {
        "It is tried again every 30 minutes meanwhile."
    };
    format!(
        "Waiting on a plan limit{on}: {why}. Its work waits, and it carries on once {until}. {retried}"
    )
}

/// What an agent held on the plan or credit limit `why` waits for,
/// short of a sign-in.
pub(crate) fn plan_wait_until(why: &str) -> &'static str {
    if reset_in(why).is_some() {
        "the limit resets"
    } else {
        "a model call works again"
    }
}

/// The opening of the prompt retrying a turn that failed on `why`.
fn after_error(why: &str) -> String {
    let why = why.trim().trim_end_matches('.');
    format!("Your last turn stopped on an error reaching the model ({why}).")
}

/// The prompt asking an agent to carry on after `opening`, with `asks`
/// (subject and marker each) it owes.
pub(crate) fn carry_on(opening: &str, asks: &[(String, String)]) -> String {
    let mut text = format!("{opening} Carry on where you left off");
    if asks.is_empty() {
        text.push('.');
        return text;
    }
    text.push_str(", you still owe these reports:\n");
    for (subject, marker) in asks {
        text.push_str(&format!("- {marker}\"{subject}\"\n"));
    }
    text.push_str(
        "\nFinish that work, then end your turn with your report: it goes back on its own. If \
         you are blocked, end your turn saying what blocks you.",
    );
    text
}

/// What a row and chat say of a turn retried after `why`, retry `attempt`
/// in `wait` ms.
fn retry_note(why: &str, attempt: u32, wait: u64) -> String {
    let why = why.trim().trim_end_matches('.');
    format!(
        "Retrying after an error ({attempt}/{}) in {}: {why}",
        state::MAX_TURN_RETRIES + state::SLOW_RETRIES,
        minutes(wait)
    )
}

/// `ms` as whole minutes, at least one: `4 min`.
fn minutes(ms: u64) -> String {
    format!("{} min", (ms / 60_000).max(1))
}

#[cfg(test)]
mod refused_token_tests {
    use super::refused_token;

    #[test]
    fn only_a_refused_token_is_refreshed() {
        for refused in [
            "API error (status 401): OAuth access token has been revoked",
            "authentication_error: OAuth token has expired",
        ] {
            assert!(refused_token(refused), "{refused}");
        }
        for other in [
            "API error (status 403): forbidden",
            "authentication_error: invalid x-api-key",
        ] {
            assert!(!refused_token(other), "{other}");
        }
    }
}
