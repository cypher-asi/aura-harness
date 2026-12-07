//! Taking in another queue's entries of the same repo, at a hand-off
//! between the cloud runner and the hub (`docs/merge-queue-runner.md` §6).

use super::QueueState;
use crate::entry::{EntryId, MergeEntry, MergeStatus};
use chrono::{DateTime, Utc};

/// What [`QueueState::import`] changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Imported {
    /// Entries this queue lacked, now at its end
    pub added: Vec<EntryId>,
    /// Entries that finished on the other side: merged or failed here now
    pub finished: Vec<MergeEntry>,
    /// Entries changed in all, those included
    pub changed: usize,
    /// Mirrored entries that kept this queue's id, each with the runner's
    /// it couldn't take: a running or finished entry here has that one
    /// ([`crate::Naming::Clash`])
    pub kept_ids: Vec<(EntryId, EntryId)>,
}

impl QueueState {
    /// Take in `entries` from another queue of the same repo at `now`; an
    /// entry is the same as one here when its branch and head are. One
    /// this queue lacks joins the end, under its own id when no entry
    /// here has it, else under a new id of this queue (a running one
    /// queued again, as recovery would); one both have keeps the record
    /// changed last, so a finish on either side wins over a wait, and
    /// keeps this queue's id: the runner names entries. The next id moves
    /// past every id taken in, so this queue never gives one of them to
    /// another push. The sending queue sets the order for entries it knows. A finished entry this
    /// queue lacks that finished before its last clear, or no later than
    /// the newest entry it archived, stays out
    /// ([`QueueState::cleared_away`], [`QueueState::archived_away`]).
    pub fn import(&mut self, entries: Vec<MergeEntry>, now: DateTime<Utc>) -> Imported {
        let order: std::collections::HashMap<_, _> = entries
            .iter()
            .enumerate()
            .map(|(i, e)| ((e.branch.clone(), e.head.clone()), i))
            .collect();
        let mut imported = Imported::default();
        for incoming in entries {
            if let Some(seq) = incoming.id.seq() {
                self.next_seq = self.next_seq.max(seq + 1);
            }
            let known = self
                .entries
                .iter()
                .position(|entry| entry.branch == incoming.branch && entry.head == incoming.head);
            match known {
                Some(at) => self.take_known(at, incoming, &mut imported),
                None if self.cleared_away(&incoming) || self.archived_away(&incoming) => {}
                None => self.add_imported(incoming, now, &mut imported),
            }
        }
        self.entries.sort_by_cached_key(|e| {
            order
                .get(&(e.branch.clone(), e.head.clone()))
                .copied()
                .unwrap_or(usize::MAX)
        });
        imported
    }

    /// Take in `incoming`, the push the entry at `at` is.
    fn take_known(&mut self, at: usize, incoming: MergeEntry, imported: &mut Imported) {
        let Some(entry) = self.entries.get_mut(at) else {
            return;
        };
        if takes_over(entry, &incoming) {
            let id = entry.id.clone();
            let was_finished = entry.status.is_finished();
            *entry = MergeEntry {
                id,
                tested_by: None,
                place: None,
                ..incoming
            };
            if !was_finished && entry.status.is_finished() {
                imported.finished.push(entry.clone());
            }
            imported.changed += 1;
        }
    }

    /// Add `incoming`, a push this queue lacks, at the end.
    fn add_imported(&mut self, mut entry: MergeEntry, now: DateTime<Utc>, imported: &mut Imported) {
        if entry.id.seq().is_none() || self.has_id(&entry.id) {
            entry.id = EntryId::from_seq(self.next_seq);
            self.next_seq += 1;
        }
        if entry.status == MergeStatus::Running {
            entry.status = MergeStatus::Queued;
            entry.started_at = None;
        }
        entry.tested_by = None;
        entry.place = None;
        entry.updated_at = Some(now);
        imported.added.push(entry.id.clone());
        self.entries.push(entry);
        imported.changed += 1;
    }
}

/// Whether `incoming` replaces `entry`, the same push: it finished where
/// `entry` didn't, or both finished or both wait and it changed later.
fn takes_over(entry: &MergeEntry, incoming: &MergeEntry) -> bool {
    if entry.status == MergeStatus::Running {
        return false;
    }
    match (entry.status.is_finished(), incoming.status.is_finished()) {
        (false, true) => true,
        (true, false) => false,
        _ => incoming.updated_at > entry.updated_at && incoming.status != MergeStatus::Running,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{MergeRequest, Origin, QueuedPush};
    use crate::state::RunOutcome;

    fn request(branch: &str) -> MergeRequest {
        MergeRequest {
            push: QueuedPush {
                branch: branch.to_string(),
                head: format!("h-{branch}"),
                remote: Some("origin".to_string()),
            },
            origin: Origin::default(),
        }
    }

    #[test]
    fn a_hand_off_adds_what_is_missing_and_keeps_every_finish() {
        let now = Utc::now();
        let mut runner = QueueState::default();
        let mut hub = QueueState::default();
        for branch in ["a", "b"] {
            runner.enqueue(request(branch), now);
            hub.enqueue(request(branch), now);
        }
        hub.enqueue(request("c"), now);
        // The runner landed `a` and is running `b` when the hub takes over.
        let a = runner.claim_next(now).unwrap().id;
        let merged = RunOutcome::Merged {
            merged: "m1".to_string(),
            note: "landed".to_string(),
            pr: None,
        };
        runner.finish(&a, merged, now);
        runner.claim_next(now);

        let imported = hub.import(runner.entries.clone(), now);

        assert_eq!(imported.changed, 1, "only `a`'s finish is news");
        assert_eq!(imported.finished.len(), 1);
        assert!(imported.added.is_empty());
        let status = |branch: &str| {
            hub.entries
                .iter()
                .find(|entry| entry.branch == branch)
                .map(|entry| entry.status)
        };
        assert_eq!(status("a"), Some(MergeStatus::Merged));
        assert_eq!(status("b"), Some(MergeStatus::Queued));
        assert_eq!(status("c"), Some(MergeStatus::Queued));

        // The other way, the runner gets `c`, waiting, under its own id.
        assert_eq!(runner.import(hub.entries.clone(), now).added.len(), 1);
        let c = runner
            .entries
            .iter()
            .find(|entry| entry.branch == "c")
            .unwrap();
        assert_eq!((c.id.as_str(), c.status), ("q3", MergeStatus::Queued));
        assert_eq!(
            runner.import(hub.entries.clone(), now).changed,
            0,
            "idempotent"
        );
    }
}
