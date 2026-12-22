//! Holding a member whose start on a cloud machine failed, its work kept.
//!
//! A start that a plan or credit limit stopped is held as a turn on that
//! limit is ([`hold_start_for_plan`]), not retried on the start's timer:
//! each try would launch a machine only for its first model call to be
//! refused again. It is started once the limit resets, an account is
//! linked or a model call works ([`waits_to_start`]).

use super::{minutes, now, plan_wait_until, reset_in, state, Trouble};
use crate::event_loop::subagents::lock;
use crate::event_loop::LoopState;
use aura_core_types::AgentId;
use tracing::warn;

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

/// `agent`'s cloud start stopped on the plan or credit limit `why`: hold
/// it, its work kept, until the reset `why` names, else until a model
/// call works again, an account is linked or the half-hourly probe. No
/// start retry is spent, and its channel hears of the limit as for a
/// turn. Returns what its chat says of the wait.
pub(crate) async fn hold_start_for_plan(
    state: &LoopState<'_>,
    agent: AgentId,
    why: &str,
) -> String {
    warn!(%agent, %why, "A plan or credit limit stopped a cloud start; its work waits");
    state.hub.recovery.pause_for_plan(agent, why, now());
    state.hub.inbox.park(agent);
    let trouble = Trouble::PlanLimit(why.to_string());
    crate::event_loop::coordinator_view::troubles::note_hold(state, agent, &trouble).await;
    let retried = if reset_in(why).is_some() {
        "It is not started until then."
    } else {
        "A start is tried again every 30 minutes meanwhile."
    };
    let until = plan_wait_until(why);
    let why = super::account::plain_error(why);
    let why = why.trim().trim_end_matches('.');
    format!(
        "Waiting on a plan limit: {why}. Its work waits, and it starts on a cloud machine once \
         {until}. {retried}"
    )
}

/// Whether `agent`, let go of a plan hold, has its start to make: a
/// member that runs only in the cloud and has no machine. One with a
/// machine is asked to carry on its turn instead.
pub(super) fn waits_to_start(state: &LoopState<'_>, agent: AgentId) -> bool {
    lock(&state.hub.cloud_members).contains(&agent) && !state.cloud.is_cloud(agent)
}
