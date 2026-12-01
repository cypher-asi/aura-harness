//! Moving an agent and the agents under it to the Archive, as `/archive`,
//! a member whose task is done and a coordinator's `manage_members` do.

use super::*;
use crate::agent_registry::AgentRegistryError;

/// Archive `agent`, `subtree` being it and the agents under it: their
/// cloud machines go with their records kept, then their worktrees that
/// hold no uncommitted work.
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
    super::worktrees::release(&state.hub, subtree).await;
    Ok(())
}
