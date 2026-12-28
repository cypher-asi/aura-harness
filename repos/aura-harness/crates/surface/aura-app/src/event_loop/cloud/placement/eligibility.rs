//! A channel's chat still belongs to its coordinator when its registry
//! entry is archived. A Cloud click in that chat brings it back first.
//! Leaving it archived would make the archive worker recall the new VM.

use super::*;
use crate::event_loop::{agents, channels, inbox};

// Archiving a channel updates its own record, not the coordinator's row.
pub(in crate::event_loop::cloud) fn live_channel(agents: &AgentHub, agent: AgentId) -> bool {
    inbox::agent_channel(agents, agent)
        .is_some_and(|channel| !channel.archived && channel.coordinator == agent)
}

/// Called on both paths after validating the account and machine owner.
pub(super) async fn prepare(
    state: &LoopState<'_>,
    hub: &CloudHub,
    agent: AgentId,
) -> Result<(), String> {
    if hub.archive_sealed(agent) {
        return Err(
            "This machine was sealed for archiving. Wait for its release before moving the agent."
                .into(),
        );
    }
    let agents = &state.hub;
    let archived = {
        let registry = lock(&agents.registry);
        let Some(entry) = registry.find(agent).filter(|row| !row.removed) else {
            return Err("This agent was removed and can't move to the cloud.".into());
        };
        if !entry.archived && !channels::is_coordinator(entry.definition.as_deref()) {
            return Ok(());
        }
        if entry.archived
            && registry
                .project_of(agent)
                .is_none_or(|project| project.removed)
        {
            return Err("This archived agent has no active project.".into());
        }
        entry.archived
    };

    // An archived member or a coordinator whose channel is itself
    // archived needs a separate, explicit restore.
    if !live_channel(agents, agent) {
        if !archived {
            return Err("This coordinator has no active channel. Cloud move cancelled.".into());
        }
        return Err("Restore this agent from the Archive before moving it to the cloud.".into());
    }
    if !archived {
        return Ok(());
    }
    lock(&agents.registry)
        .restore_for_cloud(agent)
        .map_err(|err| format!("Could not restore the coordinator before moving it: {err}"))?;
    info!(%agent, "Restored the channel coordinator for an explicit cloud move");
    agents::send_agent_list(state).await;
    Ok(())
}

/// A saved placement may have been skipped during startup. Check it on
/// the move task before changing the destination or activating a hub.
pub(super) async fn reconnect(
    hub: &Arc<CloudHub>,
    console: &BootConsoleUi,
    agent: AgentId,
) -> bool {
    let verified = console
        .report(async |boot| {
            boot.run(
                BootStage::CheckPlacement,
                hub.resume_saved_placement(agent, &boot),
            )
            .await
        })
        .await;
    if let Err(why) = verified {
        console
            .end(
                false,
                format!("Could not reconnect the cloud machine. {why}"),
            )
            .await;
        return false;
    }
    true
}
