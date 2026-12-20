//! The user's `/archive` (and the Archive button): an agent and the agents
//! under it move to the Archive at once, busy ones stopped first. A
//! channel member's work is checkpointed on the remote first (R2); the
//! archive goes ahead whatever comes of that, and the member's chat and
//! channel then name what couldn't be saved (R2.2). Nothing is asked.

use super::handlers::{after_list_shrank, parse_agent, stop_busy};
use super::*;
use crate::event_loop::checkpoints::archive as guarded;

/// Move an agent, and the agents under it, to the Archive.
pub(crate) async fn handle_archive_agent(state: &mut LoopState<'_>, agent_hex: &str) {
    let Some(agent_id) = parse_agent(state, agent_hex).await else {
        return;
    };
    let Some((subtree, name)) = archivable(state, agent_id).await else {
        return;
    };
    if let Some(waiting) = guarded::hold(state, agent_id, &subtree, &name) {
        show_success(state, waiting).await;
        return;
    }
    if let Err(why) = archive_now(state, agent_id, &subtree, &name).await {
        show_error(state, why).await;
    }
}

/// Archive `agent`, whose members' work was checkpointed first
/// ([`guarded::hold`]). Returns what was done, or why not.
pub(crate) async fn archive_checked(
    state: &mut LoopState<'_>,
    agent: AgentId,
) -> Result<String, String> {
    let Some((subtree, name)) = archivable(state, agent).await else {
        return Err("it can't be archived now".to_string());
    };
    archive_now(state, agent, &subtree, &name).await
}

/// `agent`'s subtree and name, when it may be archived; the user is told
/// why not otherwise.
async fn archivable(state: &LoopState<'_>, agent_id: AgentId) -> Option<(Vec<AgentId>, String)> {
    let (subtree, name) = {
        let registry = lock(&state.hub.registry);
        (
            registry.subtree(agent_id),
            registry
                .find(agent_id)
                .map(|a| a.display_name().into_owned()),
        )
    };
    let Some(name) = name else {
        show_error(state, "Unknown agent".to_string()).await;
        return None;
    };
    // Archiving is reversible, so it does not wait for work in flight to
    // finish on its own: it stops it and carries on.
    if let Some(refusal) = super::super::cloud::archive_refusal(state, &subtree) {
        show_error(state, refusal).await;
        return None;
    }
    Some((subtree, name))
}

/// Stop what `subtree` runs and archive it. Returns what was done.
async fn archive_now(
    state: &mut LoopState<'_>,
    agent_id: AgentId,
    subtree: &[AgentId],
    name: &str,
) -> Result<String, String> {
    // Archiving gives up on what they owe, even on a turn the user
    // already stopped.
    // Work still queued for them never starts, and what an idle one owes
    // is given up now; a busy one's is when its turn ends.
    for &id in subtree {
        state.hub.inbox.take_interrupted(id);
        state.queued.drop_all(id);
        if !state.hub.is_working(id) {
            super::super::inbox::give_up_all(&state.hub, id, super::super::inbox::ARCHIVED);
        }
    }
    let stopped = stop_busy(state, subtree).await;
    match super::archive::archive_subtree(state, agent_id, subtree).await {
        Ok(()) => {
            info!(%agent_id, %name, stopped = stopped.len(), "Archived agent");
            super::super::idle_sessions::release_sessions(state, subtree).await;
            after_list_shrank(state, subtree).await;
            let message = if stopped.is_empty() {
                format!("Archived {name}")
            } else {
                format!("Archived {name}; stopped {}", stopped.join(", "))
            };
            show_success(state, message.clone()).await;
            Ok(message)
        }
        Err(e) => Err(format!("Could not archive {name}: {e}")),
    }
}
