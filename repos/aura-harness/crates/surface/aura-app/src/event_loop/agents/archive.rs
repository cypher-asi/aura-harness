//! Moving an agent and the agents under it to the Archive, as `/archive`,
//! a member whose task is done and a coordinator's `manage_members` do,
//! and bringing a member back when work comes for it there.

use super::*;
use crate::agent_registry::AgentRegistryError;
use crate::event_loop::handlers::system_message;

/// What the chat of an archived member that work came for says.
pub(crate) const BACK_FOR_WORK: &str =
    "Work came for this member, so it is back from the Archive: it is under MEMBERS again.";

/// Archive `agent`, `subtree` being it and the agents under it: their
/// cloud machines go with their records kept, their worktrees stay for
/// their project's recovery window (`worktrees::release_archived`), and
/// the local git workers are woken to sweep their branches when those
/// hold no work of their own.
///
/// # Errors
/// Why the registry couldn't archive it; their machines went already.
pub(super) async fn archive_subtree(
    state: &LoopState<'_>,
    agent: AgentId,
    subtree: &[AgentId],
) -> Result<(), AgentRegistryError> {
    super::super::cloud::on_archive(state, subtree);
    lock(&state.hub.registry).archive(agent)?;
    for &id in subtree {
        state.hub.factory_flows.take_finished(id);
        // None comes back from the Archive planning a task long gone.
        crate::event_loop::factory::follow_on::archived(&state.hub, id).await;
    }
    crate::event_loop::local_git::members_changed(&state.hub);
    Ok(())
}

/// Bring `agent` back from the Archive, with the agents under it and
/// their worktrees, when it is archived and not removed. Returns whether
/// it was brought back.
///
/// # Errors
/// Why the registry couldn't bring it back.
pub(crate) async fn restore_archived(
    hub: &AgentHub,
    agent: AgentId,
) -> Result<bool, AgentRegistryError> {
    let subtree = {
        let mut registry = lock(&hub.registry);
        if !registry
            .find(agent)
            .is_some_and(|found| found.archived && !found.removed)
        {
            return Ok(false);
        }
        registry.restore(agent)?;
        registry.subtree(agent)
    };
    super::worktrees::restore(hub, &subtree).await;
    Ok(true)
}

/// Work is about to run for `agent`: a channel member in the Archive (its
/// task done, then its push conflicted with main, say) comes back first.
/// Run while archived, its work would have no worktree, and a cloud
/// machine started for it is no live agent's, so the next app start
/// destroys it under its running turn.
pub(crate) async fn bring_back_for_work(state: &LoopState<'_>, agent: AgentId) {
    let archived = lock(&state.hub.registry)
        .find(agent)
        .is_some_and(|found| found.archived && !found.removed);
    if !archived || crate::event_loop::inbox::member_channel(&state.hub, agent).is_none() {
        return;
    }
    match restore_archived(&state.hub, agent).await {
        Ok(true) => {
            info!(%agent, "Brought an archived member back: work came for it");
            AgentUi::new(state.commands.clone(), agent)
                .send(system_message(BACK_FOR_WORK.to_string()))
                .await;
            send_agent_list(state).await;
        }
        Ok(false) => {}
        Err(error) => {
            warn!(%agent, %error, "Could not bring back an archived member that work came for");
        }
    }
}
