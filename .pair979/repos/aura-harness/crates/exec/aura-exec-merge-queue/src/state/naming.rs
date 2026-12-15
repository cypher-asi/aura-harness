//! Entry ids, which only the cloud runner hands out
//! (`docs/merge-queue-roadmap.md` §2.2): the hub's copy of the queue
//! takes each name the runner gives ([`QueueState::take_name`]), when it
//! mirrors the runner's queue and when the runner answers a push.
//!
//! ## Invariants
//!
//! - Only a waiting entry, or a run this queue only mirrors
//!   ([`MergeEntry::tested_by`]), is renamed: a run of this queue's own is
//!   finished by its id, and a finished one is history.
//! - No two entries share an id: a name another entry has is taken only
//!   from a waiting entry, which gets a new id of this queue first. A
//!   running or finished holder keeps it, and nothing changes; that can
//!   only be an id from before the runner named every entry.
//! - [`QueueState::next_seq`] stays past every id taken, so this queue
//!   never gives one twice.
//!
//! [`MergeEntry::tested_by`]: crate::MergeEntry::tested_by

use super::QueueState;
use crate::entry::{EntryId, MergeEntry, MergeStatus};

/// What [`QueueState::take_name`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Naming {
    /// The entry had the name already
    Same,
    /// The entry has it now
    Taken,
    /// The entry can't be renamed (it runs here, or finished)
    Fixed,
    /// A running or finished entry has the name: the entry keeps its own
    Clash,
}

impl QueueState {
    /// Give the entry at `at` the id `name`, the runner's for it. A
    /// waiting entry that has `name` gets a new id of this queue first.
    pub fn take_name(&mut self, at: usize, name: &EntryId) -> Naming {
        let Some(entry) = self.entries.get(at) else {
            return Naming::Fixed;
        };
        if &entry.id == name {
            return Naming::Same;
        }
        if !renamable(entry) {
            return Naming::Fixed;
        }
        if !self.free_name(name) {
            return Naming::Clash;
        }
        if let Some(entry) = self.entries.get_mut(at) {
            entry.id = name.clone();
        }
        self.count_past(name);
        Naming::Taken
    }

    /// Make `name` free for an entry to take: a waiting entry that has it
    /// gets a new id of this queue. Whether it is free now; a running or
    /// finished entry keeps it.
    pub(super) fn free_name(&mut self, name: &EntryId) -> bool {
        let Some(holder) = self.entries.iter_mut().find(|entry| &entry.id == name) else {
            return true;
        };
        if holder.status != MergeStatus::Queued {
            return false;
        }
        holder.id = EntryId::from_seq(self.next_seq);
        self.next_seq += 1;
        true
    }

    /// Move the next id past `name`, taken by an entry.
    pub(super) fn count_past(&mut self, name: &EntryId) {
        if let Some(seq) = name.seq() {
            self.next_seq = self.next_seq.max(seq + 1);
        }
    }

    /// [`Self::take_name`] for the newest entry of `branch` at `head` that
    /// may be renamed; [`Naming::Fixed`] when there is none.
    pub fn take_name_of(&mut self, branch: &str, head: &str, name: &EntryId) -> Naming {
        let at = self
            .entries
            .iter()
            .rposition(|entry| entry.branch == branch && entry.head == head && renamable(entry));
        at.map_or(Naming::Fixed, |at| self.take_name(at, name))
    }

    /// Whether an entry here has `id`.
    pub(super) fn has_id(&self, id: &EntryId) -> bool {
        self.entries.iter().any(|entry| &entry.id == id)
    }
}

/// Whether `entry` may take another name: it waits, or it is a run this
/// queue only mirrors.
fn renamable(entry: &MergeEntry) -> bool {
    entry.status == MergeStatus::Queued
        || (entry.status == MergeStatus::Running && entry.tested_by.is_some())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::entry::{MergeRequest, Origin, QueuedPush};
    use chrono::Utc;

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

    fn ids(state: &QueueState) -> Vec<(&str, &str)> {
        state
            .entries
            .iter()
            .map(|e| (e.branch.as_str(), e.id.as_str()))
            .collect()
    }

    #[test]
    fn a_waiting_entry_takes_the_runners_name_and_the_counter_moves_past_it() {
        let now = Utc::now();
        let mut hub = QueueState::default();
        hub.enqueue(push("a", "a1"), now);
        let q808 = EntryId::new("q808");
        assert_eq!(hub.take_name_of("a", "a1", &q808), Naming::Taken);
        assert_eq!(hub.take_name_of("a", "a1", &q808), Naming::Same);
        assert_eq!(ids(&hub), [("a", "q808")]);
        assert_eq!(hub.next_seq, 809);
        assert_eq!(
            hub.take_name_of("b", "b1", &q808),
            Naming::Fixed,
            "no such entry"
        );
    }

    #[test]
    fn a_waiting_holder_of_the_name_moves_and_a_finished_one_keeps_it() {
        let now = Utc::now();
        let mut hub = QueueState::default();
        hub.enqueue(push("a", "a1"), now);
        hub.enqueue(push("b", "b1"), now);
        // The runner calls `b` q1, the name `a` waits under here.
        assert_eq!(hub.take_name(1, &EntryId::new("q1")), Naming::Taken);
        assert_eq!(ids(&hub), [("a", "q3"), ("b", "q1")]);
        assert_eq!(hub.next_seq, 4);

        // `a` runs here, on the hub: it is finished by its id.
        let running = hub.claim_next(now).unwrap();
        assert_eq!(running.branch, "a");
        assert_eq!(hub.take_name(0, &EntryId::new("q9")), Naming::Fixed);
        // A name a running entry has is never taken.
        assert_eq!(hub.take_name(1, &EntryId::new("q3")), Naming::Clash);
        assert_eq!(ids(&hub), [("a", "q3"), ("b", "q1")]);
    }

    #[test]
    fn a_run_the_hub_only_mirrors_takes_the_runners_name() {
        let now = Utc::now();
        let mut hub = QueueState::default();
        hub.enqueue(push("a", "a1"), now);
        hub.claim_next(now);
        hub.entries[0].tested_by = Some("runner:r1".to_string());
        assert_eq!(hub.take_name(0, &EntryId::new("q40")), Naming::Taken);
        assert_eq!(ids(&hub), [("a", "q40")]);
    }
}
