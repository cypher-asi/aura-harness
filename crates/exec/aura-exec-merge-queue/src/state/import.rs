//! Taking in another queue's entries of the same repo, at a hand-off
//! between the cloud runner and the hub (`docs/merge-queue-runner.md` §6).

use super::QueueState;
use crate::entry::{EntryId, MergeEntry, MergeStatus};
use chrono::{DateTime, Utc};

impl QueueState {
    /// Take in `entries` from another queue of the same repo at `now`; an
    /// entry is the same as one here when its branch and head are. One
    /// this queue lacks joins the end under a new id of this queue (a
    /// running one queued again, as recovery would); one both have keeps
    /// the record changed last, so a finish on either side wins over a
    /// wait. Entries never change order. Returns how many changed.
    pub fn import(&mut self, entries: Vec<MergeEntry>, now: DateTime<Utc>) -> usize {
        let mut changed = 0;
        for incoming in entries {
            let known = self
                .entries
                .iter_mut()
                .find(|entry| entry.branch == incoming.branch && entry.head == incoming.head);
            match known {
                Some(entry) => {
                    if takes_over(entry, &incoming) {
                        let id = entry.id.clone();
                        *entry = MergeEntry { id, ..incoming };
                        changed += 1;
                    }
                }
                None => {
                    let mut entry = incoming;
                    entry.id = EntryId::from_seq(self.next_seq);
                    self.next_seq += 1;
                    if entry.status == MergeStatus::Running {
                        entry.status = MergeStatus::Queued;
                        entry.started_at = None;
                    }
                    entry.updated_at = Some(now);
                    self.entries.push(entry);
                    changed += 1;
                }
            }
        }
        changed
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

        let changed = hub.import(runner.entries.clone(), now);

        assert_eq!(changed, 1, "only `a`'s finish is news");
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
        assert_eq!(runner.import(hub.entries.clone(), now), 1);
        let c = runner
            .entries
            .iter()
            .find(|entry| entry.branch == "c")
            .unwrap();
        assert_eq!((c.id.as_str(), c.status), ("q3", MergeStatus::Queued));
        assert_eq!(runner.import(hub.entries.clone(), now), 0, "idempotent");
    }
}
