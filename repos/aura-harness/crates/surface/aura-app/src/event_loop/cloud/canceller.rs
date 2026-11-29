//! Stopping cloud turns from off the event loop.

use super::{CloudState, Shared};
use aura_core_types::AgentId;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Stops cloud turns from off the loop, as `CloudState::cancel` does.
#[derive(Clone, Default)]
pub(in crate::event_loop) struct CloudCanceller(Arc<Shared>);

impl CloudCanceller {
    /// Stop `agent`'s cloud turn. Returns whether one was running.
    pub(in crate::event_loop) fn cancel(&self, agent: AgentId) -> bool {
        self.0
            .running
            .lock()
            .get(&agent)
            .map(CancellationToken::cancel)
            .is_some()
    }
}

impl CloudState {
    /// What stops cloud turns from off the loop.
    pub(in crate::event_loop) fn canceller(&self) -> CloudCanceller {
        CloudCanceller(Arc::clone(&self.shared))
    }
}
