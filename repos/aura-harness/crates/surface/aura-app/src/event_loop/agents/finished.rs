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

use super::*;
use crate::event_loop::cloud;
use crate::event_loop::handlers::system_message;

/// What the chat of a member archived once its task was done says.
pub(crate) const ARCHIVED_DONE: &str =
    "Task done, so this member is archived: it is under ARCHIVED in the channel's MEMBERS.";

/// After a turn of `agent` settled: archive it when that turn finished
/// its task and nothing else waits on it or its subagents (no work queued
/// or under way, no report owed), unless the user may not archive it
/// (another user's cloud agent). A member whose work is checkpointed is
/// checked on the remote first, and archived after. Returns whether it
/// was archived now.
pub(crate) async fn archive_finished(state: &mut LoopState<'_>, agent: AgentId) -> bool {
    if !state.hub.factory_flows.take_finished(agent) || kept(state, agent) {
        return false;
    }
    if crate::event_loop::checkpoints::archive::verify_finished(state, agent) {
        return false;
    }
    archive_verified(state, agent).await.is_ok()
}

/// Whether finished `agent` is kept: work waits on it or its subagents,
/// or it isn't the user's to archive.
fn kept(state: &LoopState<'_>, agent: AgentId) -> bool {
    let subtree = lock(&state.hub.registry).subtree(agent);
    let busy = subtree.iter().any(|&id| {
        state.hub.is_working(id) || state.queued.len(id) > 0 || state.hub.inbox.owed_by(id) > 0
    });
    let kept = busy || cloud::archive_refusal(state, &subtree).is_some();
    if kept {
        info!(%agent, "A member finished its task but is kept: work waits on it");
    }
    kept
}

/// Archive finished `agent`, its work checked. Returns what was done.
pub(crate) async fn archive_verified(
    state: &mut LoopState<'_>,
    agent: AgentId,
) -> Result<String, String> {
    if kept(state, agent) {
        return Err("work waits on it".to_string());
    }
    let subtree = lock(&state.hub.registry).subtree(agent);
    if let Err(error) = super::archive::archive_subtree(state, agent, &subtree).await {
        warn!(%agent, error = %error, "Could not archive a member whose task is done");
        return Err(error.to_string());
    }
    info!(%agent, "Archived a member whose task is done");
    AgentUi::new(state.commands.clone(), agent)
        .send(system_message(ARCHIVED_DONE.to_string()))
        .await;
    Ok("archived".to_string())
}
