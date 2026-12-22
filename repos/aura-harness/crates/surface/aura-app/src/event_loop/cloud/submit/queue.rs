//! Queued work waits for its cloud connection, move and preceding turn.

use super::*;

/// Start the work queued for `agent` where it runs now, through
/// [`submit`]: on its machine an item at a time while it has no turn
/// running, as one that starts none (a command, a refusal) leaves the
/// next free to; else the first item on this computer. The messages
/// behind the first go in with it
/// ([`crate::event_loop::gather::take_next`]). Nothing starts while it
/// moves.
pub(in crate::event_loop) async fn start_queued(state: &mut LoopState<'_>, agent: AgentId) {
    // A held agent's queue waits for the recovery to let it go.
    if state.hub.recovery.is_held(agent) || waits_for_connection(state, agent) {
        return;
    }
    while !state.cloud.is_running(agent) && !state.cloud.is_moving(agent) {
        let Some(work) = crate::event_loop::gather::take_next(state, agent) else {
            return;
        };
        crate::event_loop::hud::send_queued(state, agent).await;
        if let Some(work) = submit(state, agent, work).await {
            crate::event_loop::start_work::start_work(state, agent, work).await;
            return;
        }
    }
}

pub(in crate::event_loop) fn waits_for_connection(state: &LoopState<'_>, agent: AgentId) -> bool {
    state.cloud.awaiting_connection(agent)
        || (state.cloud.connecting() && lock(&state.hub.cloud_members).contains(&agent))
}

/// Keep work in order while the saved cloud machines are being checked.
pub(super) async fn after_connection(
    state: &mut LoopState<'_>,
    agent: AgentId,
    work: Work,
) -> Option<Work> {
    if !waits_for_connection(state, agent) {
        return Some(work);
    }
    state.queued.push_back(agent, work);
    crate::event_loop::hud::send_queued(state, agent).await;
    None
}
