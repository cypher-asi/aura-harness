//! Entry ids shared between the hub's queue and its cloud runner's
//! (`docs/merge-queue-runner.md` §4): the hub names each entry, and the
//! runner takes the hub's name for its copy whenever it can.
//!
//! ## Invariants
//!
//! - Only a waiting entry is renamed: a running one is finished by its
//!   id, and a finished one is history.
//! - No two entries share an id: a name another entry has is taken only
//!   from a waiting entry, which gets a new id of this queue first.
//! - [`QueueState::next_seq`] stays past every id taken, so this queue
//!   never gives one twice.

use super::{Enqueued, QueueState};
use crate::entry::{EntryId, MergeRequest, MergeStatus};
use chrono::{DateTime, Utc};

impl QueueState {
    /// Queue `request` at `now`, as [`QueueState::enqueue`] does, under
    /// `id` when given: the entry the push is in takes it while it waits,
    /// unless another entry has it.
    pub fn enqueue_as(
        &mut self,
        request: MergeRequest,
        id: Option<&EntryId>,
        now: DateTime<Utc>,
    ) -> Enqueued {
        let enqueued = self.enqueue(request, now);
        let Some(id) = id else {
            return enqueued;
        };
        if self.has_id(id) || !self.rename_waiting(enqueued.id(), id) {
            return enqueued;
        }
        match enqueued {
            Enqueued::Added(_) => Enqueued::Added(id.clone()),
            Enqueued::Updated(_) => Enqueued::Updated(id.clone()),
            Enqueued::Duplicate(_) => Enqueued::Duplicate(id.clone()),
        }
    }

    /// Give the waiting entry `from` the id `to`, which the other queue
    /// knows it by. A waiting entry that has `to` gets a new id first;
    /// a running or finished one keeps it, and nothing changes, as when
    /// `from` doesn't wait. Returns
    /// whether `from` is `to` now.
    pub(super) fn adopt_id(&mut self, from: &EntryId, to: &EntryId) -> bool {
        if from == to {
            return true;
        }
        let waits = |id: &EntryId| {
            self.entries
                .iter()
                .any(|entry| &entry.id == id && entry.status == MergeStatus::Queued)
        };
        if !waits(from) {
            return false;
        }
        if let Some(holder) = self.entries.iter().find(|entry| &entry.id == to) {
            if holder.status != MergeStatus::Queued {
                return false;
            }
            let fresh = EntryId::from_seq(self.next_seq);
            self.next_seq += 1;
            self.rename_waiting(to, &fresh);
        }
        self.rename_waiting(from, to)
    }

    /// Rename the waiting entry `from` to `to`, moving the next id past
    /// it. Returns whether there was one.
    fn rename_waiting(&mut self, from: &EntryId, to: &EntryId) -> bool {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| &entry.id == from && entry.status == MergeStatus::Queued)
        else {
            return false;
        };
        entry.id = to.clone();
        if let Some(seq) = to.seq() {
            self.next_seq = self.next_seq.max(seq + 1);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::entry::{Origin, QueuedPush};

    fn push(branch: &str, head: &str) -> MergeRequest {
        MergeRequest {
            push: QueuedPush {
                branch: branch.to_string(),
                head: head.to_string(),
                remote: None,
            },
            origin: Origin::default(),
        }
    }

    #[test]
    fn a_push_takes_the_hubs_id_while_it_is_free() {
        let now = Utc::now();
        let mut runner = QueueState::default();
        let q808 = EntryId::new("q808");
        let added = runner.enqueue_as(push("a", "a1"), Some(&q808), now);
        assert_eq!(added, Enqueued::Added(q808.clone()));
        assert_eq!(runner.next_seq, 809);
        let updated = runner.enqueue_as(push("a", "a2"), Some(&EntryId::new("q811")), now);
        assert_eq!(updated, Enqueued::Updated(EntryId::new("q811")));
        // Taken by another entry: the push keeps the runner's own id.
        let other = runner.enqueue_as(push("b", "b1"), Some(&EntryId::new("q811")), now);
        assert_eq!(other, Enqueued::Added(EntryId::new("q812")));
        // A running entry keeps its id.
        runner.claim_next(now);
        let dup = runner.enqueue_as(push("a", "a2"), Some(&EntryId::new("q900")), now);
        assert_eq!(dup, Enqueued::Duplicate(EntryId::new("q811")));
    }

    #[test]
    fn an_id_a_waiting_entry_has_moves_it_to_a_new_one() {
        let now = Utc::now();
        let mut runner = QueueState::default();
        let a = runner.enqueue(push("a", "a1"), now).id().clone();
        let b = runner.enqueue(push("b", "b1"), now).id().clone();
        assert!(runner.adopt_id(&b, &a));
        let ids: Vec<(&str, &str)> = runner
            .entries
            .iter()
            .map(|e| (e.branch.as_str(), e.id.as_str()))
            .collect();
        assert_eq!(ids, [("a", "q3"), ("b", "q1")]);
        runner.claim_next(now);
        assert!(
            !runner.adopt_id(&EntryId::new("q3"), &EntryId::new("q1")),
            "q3 runs"
        );
    }
}
