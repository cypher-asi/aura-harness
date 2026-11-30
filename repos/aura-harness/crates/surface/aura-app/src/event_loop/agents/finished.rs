//! A channel member is archived once the task handed out to it, by the
//! coordinator or as the channel's planner, is done: its factory flow saw
//! what it built shipped, or its planning found nothing to plan
//! (`factory::flow::Flows::take_finished`). A task the user typed into
//! its chat leaves it a member. Its report has gone back to the
//! coordinator by then. Archiving it is `/archive`'s: its cloud
//! machine is destroyed with its record kept, and its worktree is let go
//! of when clean; it moves to the channel's ARCHIVE and to the Archive
//! tab. Unlike `/archive`, the agent on screen stays on screen, so the
//! user reading the member's chat keeps reading it.

use super::*;
use crate::event_loop::cloud;
use crate::event_loop::handlers::system_message;

/// What the chat of a member archived once its task was done says.
pub(crate) const ARCHIVED_DONE: &str =
    "Task done, so this member is archived: it is under ARCHIVE in the channel's MEMBERS.";

/// After a turn of `agent` settled: archive it when that turn finished
/// its task and nothing else waits on it or its subagents (no work queued
/// or under way, no report owed), unless the user may not archive it
/// (another user's cloud agent). Returns whether it was archived.
pub(crate) async fn archive_finished(state: &mut LoopState<'_>, agent: AgentId) -> bool {
    if !state.hub.factory_flows.take_finished(agent) {
        return false;
    }
    let subtree = lock(&state.hub.registry).subtree(agent);
    let busy = subtree.iter().any(|&id| {
        state.hub.is_working(id) || state.queued.len(id) > 0 || state.hub.inbox.owed_by(id) > 0
    });
    if busy || cloud::archive_refusal(state, &subtree).is_some() {
        info!(%agent, "A member finished its task but is kept: work waits on it");
        return false;
    }
    cloud::on_archive(state, &subtree);
    let archived = lock(&state.hub.registry).archive(agent);
    if let Err(error) = archived {
        warn!(%agent, error = %error, "Could not archive a member whose task is done");
        return false;
    }
    info!(%agent, "Archived a member whose task is done");
    super::worktrees::release(&state.hub, &subtree).await;
    AgentUi::new(state.commands.clone(), agent)
        .send(system_message(ARCHIVED_DONE.to_string()))
        .await;
    true
}
