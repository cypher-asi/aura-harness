//! A channel member is archived once the task handed out to it, by the
//! coordinator or as the channel's planner, is done: its factory flow saw
//! what it built shipped, or its planning found nothing to plan
//! (`factory::flow::Flows::take_finished`). A task the user typed into
//! its chat leaves it a member. Its report has gone back to the
//! coordinator by then. Archiving it is `/archive`'s: its cloud
//! machine is destroyed with its record kept, and its worktree is let go
//! of when clean; it moves to the channel's ARCHIVED and to the Archive
//! tab. Unlike `/archive`, the agent on screen stays on screen, so the
//! user reading the member's chat keeps reading it.
//!
//! Aura doesn't take the member's word that its work is shipped (R4.3):
//! a member whose work is checkpointed is checked first, on a task of its
//! own (`checkpoints::archive::verify_finished`), and archived only when
//! its branch is on the remote with nothing left over; otherwise it stays
//! and its coordinator is told.
//!
//! A `task` sub-agent goes the same way once its final report reached its
//! parent: locally as the `task` call hands its result back or sends its
//! notice, on a cloud machine only when that machine's node says so
//! (`MeshFrame::SpawnsDone`); one that merely stopped working there is
//! not done. Every attempt's instance is marked
//! (`factory::flow::Flows::report_delivered`), new work for it calls the
//! archive off (`Flows::work_came`), and only its own subtree goes: its
//! parent and its permanent agent stay.

use super::*;
use crate::event_loop::cloud;
use crate::event_loop::handlers::system_message;

/// What the chat of a member archived once its task was done says.
pub(crate) const ARCHIVED_DONE: &str =
    "Task done, so this member is archived: it is under ARCHIVED in the channel's MEMBERS.";

/// What the chat of a sub-agent outside any channel says once it is
/// archived after its report reached its parent.
pub(crate) const ARCHIVED_REPORTED: &str =
    "Report delivered, so this sub-agent is archived: it is in the Archive tab.";

/// After a turn of `agent` settled: archive it when that turn finished
/// its task and nothing else waits on it or its subagents (no work queued
/// or under way, no report owed), unless the user may not archive it
/// (another user's cloud agent). A member whose work is checkpointed is
/// checked on the remote first, and archived after. Returns whether it
/// was archived now.
pub(crate) async fn archive_finished(state: &mut LoopState<'_>, agent: AgentId) -> bool {
    if !state.hub.factory_flows.defer_finished(agent) {
        return false;
    }
    let subtree = lock(&state.hub.registry).subtree(agent);
    if !eligible(state, agent, &subtree) {
        return false;
    }
    if crate::event_loop::checkpoints::archive::verify_finished(state, agent, &subtree) {
        return false;
    }
    archive_done(state, agent, &subtree).await.is_ok()
}

/// Machine spawns, queued work and task-board entries can settle without
/// another turn ending for their parent. Retry only signalled completions.
pub(crate) async fn retry_finished(state: &mut LoopState<'_>) {
    let mut archived = false;
    for agent in state.hub.factory_flows.pending_finished() {
        archived |= archive_finished(state, agent).await;
    }
    if archived {
        send_agent_list(state).await;
    }
}

fn eligible(state: &LoopState<'_>, agent: AgentId, subtree: &[AgentId]) -> bool {
    let hub = &state.hub;
    let protected = {
        let registry = lock(&hub.registry);
        registry.find(agent).is_none_or(|a| a.archived || a.removed)
            || subtree.iter().any(|&id| {
                registry.find(id).is_some_and(|a| {
                    crate::event_loop::channels::runs_members(a.definition.as_deref())
                })
            })
    };
    if protected || cloud::archive_refusal(state, subtree).is_some() {
        hub.factory_flows.take_finished(agent);
        return false;
    }
    !subtree.iter().any(|&id| {
        hub.is_working(id)
            || state.cloud.placement_pending(id)
            || state.cloud.is_running(id)
            || state.cloud.is_moving(id)
            || cloud::start_under_way(state, id)
            || state.queued.len(id) > 0
            || hub.inbox.owed_by(id) > 0
            || hub.inbox.awaits_delivery(id)
            || hub.inbox.is_parked(id)
            || hub.inbox.is_stopped(id)
            || hub.recovery.is_held(id)
            || hub.factory.tasks.has_current(id)
            || hub.factory_flows.stage_of(id).is_some()
    })
}

pub(crate) async fn archive_verified(
    state: &mut LoopState<'_>,
    agent: AgentId,
    ticket: u64,
) -> Result<String, String> {
    let checked = state
        .hub
        .factory_flows
        .end_check(agent, ticket, true)
        .ok_or("completion superseded")?;
    let subtree = lock(&state.hub.registry).subtree(agent);
    if !eligible(state, agent, &subtree)
        || checked != crate::event_loop::checkpoints::archive::checkable(&state.hub, &subtree)
    {
        return Err("work or membership changed during verification".into());
    }
    archive_done(state, agent, &subtree).await
}

async fn archive_done(
    state: &mut LoopState<'_>,
    agent: AgentId,
    subtree: &[AgentId],
) -> Result<String, String> {
    let member = crate::event_loop::inbox::member_channel(&state.hub, agent).is_some();
    if let Err(error) = super::archive::archive_subtree(state, agent, subtree).await {
        warn!(%agent, error = %error, "Could not archive a member whose task is done");
        return Err(error.to_string());
    }
    info!(%agent, "Archived a member whose task is done");
    AgentUi::new(state.commands.clone(), agent)
        .send(system_message(
            if member {
                ARCHIVED_DONE
            } else {
                ARCHIVED_REPORTED
            }
            .to_string(),
        ))
        .await;
    Ok("archived".to_string())
}
