//! Archived registry row + managed placement is the durable work queue,
//! including for archives retained before retry metadata was introduced.
use super::recall_home::{recall, Recall};
use super::*;
use aura_core_types::time::now_ms;

/// A recovery copy can predate the current placement. Never use it as
/// permission to seal a node or release its VM.
pub(super) fn paused(agents: &AgentHub) -> bool {
    let db = lock(&agents.registry).data_dir().join("db");
    // A damaged or unreadable marker still means recovery.
    match db.join(".aura-recovery").symlink_metadata() {
        Ok(_) => true,
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    }
}

/// An archive after the user requests a move cancels that move even
/// when an automatic recall would be unsafe. Read the record as-is.
pub(super) fn recorded_generation(agents: &AgentHub, agent: AgentId) -> Option<i64> {
    let registry = lock(&agents.registry);
    let row = registry
        .find(agent)
        .filter(|row| row.archived && !row.removed)?;
    Some(row.archived_at.map_or(0, |at| at.timestamp_millis()))
}

/// Only generations eligible for automatic recall are returned here.
/// Rechecked before sealing and again before teardown.
pub(super) fn generation(agents: &AgentHub, agent: AgentId) -> Option<i64> {
    let generation = recorded_generation(agents, agent)?;
    // The coordinator can still own a live channel despite an archived
    // registry entry. Read its channel without holding the registry lock.
    (!paused(agents) && !placement::live_channel(agents, agent)).then_some(generation)
}

pub(in crate::event_loop) fn on_archive(state: &LoopState<'_>, agents: &[AgentId]) {
    let Some(hub) = state.cloud.hub() else { return };
    for &agent in agents {
        if !hub.is_placed(agent)
            || state.cloud.shared.starts.holds(agent)
            || state.cloud.is_moving(agent)
        {
            continue;
        }
        if hub.managed_fleet() {
            schedule(state, &hub, agent, now_ms(), false);
        } else if generation(&state.hub, agent).is_some() {
            let mark = MoveMark::take(&state.cloud.shared, agent);
            recall(state, &hub, agent, Recall::Archive, mark);
        }
    }
}

pub(in crate::event_loop) fn resume_archives(state: &LoopState<'_>, now: u64, signed_in: bool) {
    let Some(hub) = state.cloud.hub().filter(|hub| hub.managed_fleet()) else {
        return;
    };
    if paused(&state.hub) {
        return;
    }
    for (hex, placed) in hub.placed() {
        if placed.turn.is_some() {
            continue;
        }
        if let Ok(agent) = AgentId::from_hex(&hex) {
            schedule(state, &hub, agent, now, signed_in);
        }
    }
}

fn schedule(state: &LoopState<'_>, hub: &Arc<CloudHub>, agent: AgentId, now: u64, signed_in: bool) {
    let Some(generation) = generation(&state.hub, agent) else {
        return;
    };
    if state.cloud.is_moving(agent)
        || state.cloud.is_running(agent)
        || state.cloud.shared.starts.holds(agent)
        || !hub.archive_due(agent, generation, now, signed_in)
        || owners::foreign_owner(state, hub, agent).is_some()
    {
        return;
    }
    let mark = MoveMark::take(&state.cloud.shared, agent);
    recall(
        state,
        hub,
        agent,
        Recall::Managed {
            generation,
            now,
            signed_in,
        },
        mark,
    );
}
