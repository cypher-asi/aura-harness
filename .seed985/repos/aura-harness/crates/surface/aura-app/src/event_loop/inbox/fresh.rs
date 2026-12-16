//! Work the coordinator assigns as fresh starts its member on a fresh
//! conversation, as the user's new session does: the member doesn't carry
//! the last conversation (its cost, and its risk of mixing two pieces of
//! work up) into the next one.
//!
//! The coordinator decides with `assign`'s `fresh`; unset, the member's
//! conversation carries on, as a new task goes to a new member and work
//! for one it has fixes or tweaks its task (`assignments::starts_fresh`).
//! The assignment is marked ([`mark_last_assignment_fresh`]); the turn
//! that takes it up ([`super::take_up`]) starts the fresh conversation
//! first, when the member is idle, so nothing running is cut. What lasts
//! outside the conversation stays: the member's memories, plans,
//! workspace and code.

use super::*;
use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::agents::AgentSession;
use crate::event_loop::LoopState;
use aura_ui::UiCommand;

/// What the member's chat says when its conversation starts over.
pub(in crate::event_loop) const FRESH_NOTE: &str =
    "New task: this conversation starts fresh. Your memories, plans and workspace are as they were.";

/// Mark the assignment `agent` was just given to start fresh.
pub(in crate::event_loop) fn mark_last_assignment_fresh(hub: &AgentHub, agent: AgentId) {
    let mut state = lock(&hub.inbox.state);
    let last = state.owed.get_mut(&agent).and_then(|owed| {
        owed.iter_mut()
            .rev()
            .find(|owed| owed.kind == InboxKind::Assignment)
    });
    if let Some(owed) = last {
        owed.fresh = true;
    }
}

/// The local turn of `agent` on `prompt` answers what it asks
/// ([`super::take_up`]); work assigned as fresh starts it on a fresh
/// conversation first.
pub(in crate::event_loop) async fn take_up_local(
    state: &LoopState<'_>,
    session: &mut AgentSession,
    agent: AgentId,
    prompt: &str,
) {
    if super::take_up(&state.hub, agent, prompt) {
        fresh_local(state, session, agent).await;
    }
}

/// Start a fresh conversation in local `session` of `agent` before its
/// turn on a fresh assignment.
pub(in crate::event_loop) async fn fresh_local(
    state: &LoopState<'_>,
    session: &mut AgentSession,
    agent: AgentId,
) {
    crate::event_loop::handlers::mark_session_start(session).await;
    session.reset();
    told(state, agent, session.started_ms).await;
}

/// Start a fresh conversation on cloud agent `agent`'s machine before its
/// turn on a fresh assignment; its local copy starts over too.
pub(in crate::event_loop) async fn fresh_cloud(state: &mut LoopState<'_>, agent: AgentId) {
    if !crate::event_loop::cloud::new_session(state, agent).await {
        warn!(%agent, "A fresh assignment carries on its conversation: the machine didn't start a new one");
        return;
    }
    if let Some(session) = state.idle.get_mut(&agent) {
        session.reset();
    }
    let started_ms = crate::event_loop::hud::new_session_start(state, agent);
    told(state, agent, started_ms).await;
}

/// Close the last task's trace, clear its todos, usage and plan for the
/// session started at `started_ms`, and say so.
async fn told(state: &LoopState<'_>, agent: AgentId, started_ms: u64) {
    state.hub.traces.close(agent);
    info!(agent = %agent.to_hex(), "A member's new task starts on a fresh conversation");
    let ui = AgentUi::new(state.commands.clone(), agent).with_shown(state.hub.record_panel.clone());
    ui.send(UiCommand::SetTodos(Vec::new())).await;
    crate::event_loop::hud::send_new_totals(&ui, started_ms).await;
    ui.send_if_shown(UiCommand::SetPlan(None)).await;
    ui.send(crate::event_loop::handlers::system_message(
        FRESH_NOTE.to_string(),
    ))
    .await;
}
