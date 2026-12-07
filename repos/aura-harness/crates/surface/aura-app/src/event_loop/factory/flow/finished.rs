//! A completion belongs to one handed-out task. Only a completion observed by
//! the settling turn and deferred by its guards may be retried by the timer.
use super::{locked, AgentId, Flows};

#[derive(Debug)]
pub(super) enum Completion {
    Fresh,
    Deferred,
    Checking { ticket: u64, members: Vec<AgentId> },
}

impl Flows {
    /// Observe the completion on the loop, retaining it until consumed or checked.
    pub(crate) fn defer_finished(&self, agent: AgentId) -> bool {
        let mut finished = locked(&self.finished);
        let Some(state @ (Completion::Fresh | Completion::Deferred)) = finished.get_mut(&agent)
        else {
            return false;
        };
        *state = Completion::Deferred;
        true
    }

    pub(crate) fn pending_finished(&self) -> Vec<AgentId> {
        locked(&self.finished)
            .iter()
            .filter_map(|(&id, state)| matches!(state, Completion::Deferred).then_some(id))
            .collect()
    }

    pub(crate) fn begin_check(&self, agent: AgentId, members: Vec<AgentId>) -> Option<u64> {
        let mut finished = locked(&self.finished);
        let state @ Completion::Deferred = finished.get_mut(&agent)? else {
            return None;
        };
        let ticket = self
            .next_check
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        *state = Completion::Checking { ticket, members };
        Some(ticket)
    }

    /// Ignore stale answers (new assignment, explicit archive, or later check).
    pub(crate) fn end_check(
        &self,
        agent: AgentId,
        ticket: u64,
        clean: bool,
    ) -> Option<Vec<AgentId>> {
        let mut finished = locked(&self.finished);
        if !matches!(finished.get(&agent), Some(Completion::Checking {ticket: t, ..}) if *t == ticket)
        {
            return None;
        }
        let Some(Completion::Checking { members, .. }) = finished.remove(&agent) else {
            return None;
        };
        if clean {
            finished.insert(agent, Completion::Deferred);
        }
        Some(members)
    }

    pub(crate) fn take_finished(&self, agent: AgentId) -> bool {
        locked(&self.finished).remove(&agent).is_some()
    }
}
