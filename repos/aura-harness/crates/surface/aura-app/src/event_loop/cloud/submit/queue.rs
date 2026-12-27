//! Queued work waits for its cloud connection, move and preceding turn.

use super::*;

/// A submission that has to wait again keeps its position in the queue.
#[derive(Clone, Copy)]
pub(super) enum Source {
    Incoming,
    Queued,
}

impl Source {
    pub(super) async fn defer(self, state: &mut LoopState<'_>, agent: AgentId, work: Work) {
        match self {
            Self::Incoming => state.queued.push_back(agent, work),
            Self::Queued => state.queued.push_front(agent, work),
        }
        crate::event_loop::hud::send_queued(state, agent).await;
    }
}

/// Start the work queued for `agent` where it runs now, through
/// [`submit`]: on its machine an item at a time while it has no turn
/// running, as one that starts none (a command, a refusal) leaves the
/// next free to; else the first item on this computer. The messages
/// behind the first go in with it
/// ([`crate::event_loop::gather::take_next`]). Nothing starts while it
/// moves.
pub(in crate::event_loop) async fn start_queued(state: &mut LoopState<'_>, agent: AgentId) {
    // A submission can start a reconnect and queue itself again. Recheck
    // before popping more work so the loop can install that connection.
    while !state.cloud.is_running(agent)
        && !state.cloud.is_moving(agent)
        && !state.hub.recovery.is_held(agent)
        && !waits_for_connection(state, agent)
    {
        let Some(work) = crate::event_loop::gather::take_next(state, agent) else {
            return;
        };
        crate::event_loop::hud::send_queued(state, agent).await;
        if let Some(work) = submit_from(state, agent, work, Source::Queued).await {
            crate::event_loop::start_work::start_work(state, agent, work).await;
            return;
        }
    }
}

fn waits_for_connection(state: &LoopState<'_>, agent: AgentId) -> bool {
    state.cloud.awaiting_connection(agent)
        // Restored coordinators may be absent from cloud_members until their
        // first submission. On a cloud hub they still need the connection.
        || (state.cloud.connecting()
            && (state.hub.is_cloud_hub() || lock(&state.hub.cloud_members).contains(&agent)))
}

/// Keep work in order while the saved cloud machines are being checked.
pub(super) async fn after_connection(
    state: &mut LoopState<'_>,
    agent: AgentId,
    work: Work,
    source: Source,
) -> Option<Work> {
    if state.cloud.needs_connection(agent).await {
        if !super::super::offline::reconnect(state, agent).await
            && !state.hub.recovery.manual_start_wait(agent)
        {
            return None;
        }
    } else if !waits_for_connection(state, agent) {
        return Some(work);
    }
    source.defer(state, agent, work).await;
    None
}
