//! Cloud-hub mode in the event loop (`docs/aura-in-the-cloud.md` P6a).
//!
//! ## Invariants
//!
//! - The mode is set once, as the session opens, and never changes
//!   ([`AgentHub::set_hub_mode`]).
//! - A cloud hub runs no agent in its own process. Every agent,
//!   coordinators included, is a cloud member: its first work places it
//!   on a machine of its own through the existing placement path
//!   ([`AgentHub::claim_for_cloud`]), and a failed placement leaves it
//!   waiting with the reason. Nothing falls back to running here: work
//!   that reaches the local runner anyway is refused
//!   ([`refused_here`]).
//! - Anything that asks to run an agent, a terminal or a merge here is
//!   answered with [`RUNS_NO_AGENTS`].

pub(crate) mod boxd_key;

use super::subagents::{lock, AgentHub};
use super::LoopState;
use crate::hub_mode::{HubMode, RUNS_NO_AGENTS};
use aura_core_types::AgentId;
use tracing::warn;

impl AgentHub {
    /// Where this hub runs: [`HubMode::Local`] unless the session opened
    /// as a cloud hub.
    pub(crate) fn hub_mode(&self) -> HubMode {
        self.hub_mode_cell().get().copied().unwrap_or_default()
    }

    /// Whether this is a cloud hub, which runs no agent itself.
    pub(crate) fn is_cloud_hub(&self) -> bool {
        self.hub_mode().is_cloud()
    }

    /// Set where this hub runs, once, before its event loop starts. A
    /// second call is ignored with a warning: the mode never changes
    /// while the hub runs.
    pub fn set_hub_mode(&self, mode: HubMode) {
        if self.hub_mode_cell().set(mode).is_err() && self.hub_mode() != mode {
            warn!(
                kept = ?self.hub_mode(),
                asked = ?mode,
                "The hub's mode is set once; kept the first"
            );
        }
    }

    /// On a cloud hub, make `agent` a cloud member that has yet to start,
    /// so its work places it on a machine instead of running it here.
    /// Returns whether it did (always `false` on a local hub).
    pub(crate) fn claim_for_cloud(&self, agent: AgentId) -> bool {
        if !self.is_cloud_hub() {
            return false;
        }
        if lock(&self.cloud_members).insert(agent) {
            lock(&self.cloud_starts).insert(agent);
        }
        true
    }
}

/// Why `hub` won't run work of its own, or `None` when it may: a cloud
/// hub runs none.
pub(crate) fn refused_here(hub: &AgentHub) -> Option<&'static str> {
    hub.is_cloud_hub().then_some(RUNS_NO_AGENTS)
}

/// On a cloud hub, turn away work for `agent` that reached the local
/// runner: give up what it owes, say why in its chat, and return `true`.
/// On a local hub, return `false`.
pub(super) async fn refuse_run(state: &LoopState<'_>, agent: AgentId) -> bool {
    let Some(why) = refused_here(&state.hub) else {
        return false;
    };
    warn!(%agent, "Work reached a cloud hub's local runner; refused");
    super::cloud::submit::refused(state, agent, why.to_string()).await;
    true
}
