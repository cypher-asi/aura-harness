//! A completion belongs to one handed-out task. Only a completion observed by
//! the settling turn or recovered from the saved inbox may be retried.
//!
//! A `task` sub-agent's completion is its final report reaching its parent
//! ([`Flows::report_delivered`]): its work has settled by then, so it starts
//! out deferred. New work for it takes that completion back
//! ([`Flows::work_came`]); a member's completion stays until it is archived
//! or handed a new task ([`Flows::assign`]).
use super::{locked, AgentId, Flows};

#[derive(Debug)]
pub(super) enum Completion {
    Fresh,
    Deferred,
    Checking { ticket: u64, members: Vec<AgentId> },
}

impl Flows {
    /// Save member intents, not sub-agent reports or process-local check tickets.
    pub(crate) fn archive_intents(&self) -> Vec<String> {
        let finished = locked(&self.finished);
        let reported = locked(&self.reported);
        let mut ids: Vec<_> = finished
            .keys()
            .filter(|id| !reported.contains(id))
            .map(AgentId::to_hex)
            .collect();
        ids.sort_unstable();
        ids
    }

    /// A check interrupted by shutdown must run again from scratch.
    pub(crate) fn restore_finished(&self, agent: AgentId) {
        if !self.stages().contains_key(&agent) {
            locked(&self.finished)
                .entry(agent)
                .or_insert(Completion::Deferred);
        }
    }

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
        keep_pending: bool,
    ) -> Option<Vec<AgentId>> {
        let mut finished = locked(&self.finished);
        if !matches!(finished.get(&agent), Some(Completion::Checking {ticket: t, ..}) if *t == ticket)
        {
            return None;
        }
        let Some(Completion::Checking { members, .. }) = finished.remove(&agent) else {
            return None;
        };
        if keep_pending {
            finished.insert(agent, Completion::Deferred);
        } else {
            locked(&self.reported).remove(&agent);
        }
        Some(members)
    }

    pub(crate) fn take_finished(&self, agent: AgentId) -> bool {
        locked(&self.reported).remove(&agent);
        locked(&self.finished).remove(&agent).is_some()
    }

    /// The final report of `agent`, a `task` sub-agent, reached its parent:
    /// it is finished, to be archived once nothing waits on it. A check
    /// already under way for it is left to finish.
    pub(crate) fn report_delivered(&self, agent: AgentId) {
        locked(&self.finished)
            .entry(agent)
            .or_insert(Completion::Deferred);
        locked(&self.reported).insert(agent);
    }

    /// New work came for `agent`: when it is a sub-agent whose report was
    /// delivered, its pending archive is called off. Returns whether one was.
    pub(crate) fn work_came(&self, agent: AgentId) -> bool {
        let reported = locked(&self.reported).remove(&agent);
        reported && self.take_finished(agent)
    }
}
