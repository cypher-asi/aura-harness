//! Claiming several entries at once for a batch, and putting entries
//! back that a batch ended without running to their end.

use super::{start, QueueState};
use crate::entry::{EntryId, MergeEntry, MergeStatus};
use crate::tree::TreePlace;
use chrono::{DateTime, Utc};

impl QueueState {
    /// Start up to `max` queued entries at `now`, oldest first, for one
    /// batch, and return them. They are the oldest waiting entry and the
    /// ones after it that push to the same remote, stopping at the first
    /// that doesn't: entries never land out of order. Parked entries and
    /// those of a throttled branch ([`Self::retry_at`]) are skipped, as by
    /// [`Self::claim_next`]. Empty while one runs, a hold
    /// waits or none waits.
    pub fn claim_batch(&mut self, max: usize, now: DateTime<Utc>) -> Vec<MergeEntry> {
        if !self.may_start(now) {
            return Vec::new();
        }
        let mut remote = None;
        let mut claimed = Vec::new();
        let throttled = self.throttled_branches(now);
        let waiting = self.entries.iter_mut().filter(|entry| {
            entry.status == MergeStatus::Queued
                && entry.parked_at.is_none()
                && !throttled.contains(&entry.branch)
        });
        for entry in waiting {
            if claimed.len() >= max.max(1) {
                break;
            }
            match &remote {
                None => remote = Some(entry.remote.clone()),
                Some(first) if *first != entry.remote => break,
                Some(_) => {}
            }
            start(entry, now);
            claimed.push(entry.clone());
        }
        claimed
    }

    /// Put the running entries `ids` back in their places at `now`,
    /// uncharged, saying `why`: a batch ended without running them to
    /// their end. Returns how many went back.
    pub fn release(&mut self, ids: &[EntryId], why: &str, now: DateTime<Utc>) -> usize {
        let mut released = 0;
        for entry in &mut self.entries {
            if entry.status != MergeStatus::Running || !ids.contains(&entry.id) {
                continue;
            }
            put_back(entry, why, now);
            released += 1;
        }
        released
    }

    /// Mark `branch`'s failed entries older than `merged`, which just
    /// merged, as superseded by it: the later push fixed or replaced them.
    pub(super) fn supersede_failures(&mut self, branch: &str, merged: &EntryId) {
        let Some(at) = self.entries.iter().position(|e| &e.id == merged) else {
            return;
        };
        for entry in &mut self.entries[..at] {
            if entry.branch == branch && entry.is_open_failure() {
                entry.superseded_by = Some(merged.clone());
            }
        }
    }

    /// Record that the open entry `id` is at `place` in the queue's tree
    /// ([`crate::tree::place`]), or nowhere in one. Returns whether that
    /// changed it; a finished entry has no place.
    pub fn set_place(&mut self, id: &EntryId, place: Option<TreePlace>) -> bool {
        let open = self
            .entries
            .iter_mut()
            .find(|entry| &entry.id == id && !entry.status.is_finished());
        match open {
            Some(entry) if entry.place != place => {
                entry.place = place;
                true
            }
            _ => false,
        }
    }
}

/// Put the running `entry` back in its place at `now`, uncharged, saying
/// `why`: its run ended without judging it.
pub(super) fn put_back(entry: &mut MergeEntry, why: &str, now: DateTime<Utc>) {
    entry.status = MergeStatus::Queued;
    entry.started_at = None;
    entry.updated_at = Some(now);
    entry.attempts = entry.attempts.saturating_sub(1);
    entry.detail = Some(why.to_string());
    entry.place = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{MergeRequest, Origin, QueuedPush};
    use crate::state::RunOutcome;

    fn push(state: &mut QueueState, branch: &str, remote: Option<&str>) -> EntryId {
        let request = MergeRequest {
            push: QueuedPush {
                branch: branch.to_string(),
                head: format!("h-{branch}"),
                remote: remote.map(str::to_string),
            },
            origin: Origin::default(),
        };
        state.enqueue(request, Utc::now()).id().clone()
    }

    fn branches(entries: &[MergeEntry]) -> Vec<&str> {
        entries.iter().map(|entry| entry.branch.as_str()).collect()
    }

    #[test]
    fn a_batch_takes_the_oldest_entries_in_order_up_to_its_size() {
        let mut state = QueueState::default();
        for branch in ["a", "b", "c", "d"] {
            push(&mut state, branch, Some("origin"));
        }
        let claimed = state.claim_batch(3, Utc::now());
        assert_eq!(branches(&claimed), ["a", "b", "c"]);
        assert!(claimed
            .iter()
            .all(|entry| entry.status == MergeStatus::Running && entry.attempts == 1));
        assert!(
            state.claim_batch(3, Utc::now()).is_empty(),
            "one run at a time"
        );
        assert!(state.claim_next(Utc::now()).is_none());
    }

    #[test]
    fn a_place_goes_when_its_entry_starts_goes_back_or_finishes() {
        use crate::tree::{PlaceAt, TreePlace};
        let mut state = QueueState::default();
        let id = push(&mut state, "a", Some("origin"));
        let passed = Some(TreePlace::on(1, PlaceAt::Passed));
        assert!(state.set_place(&id, passed));
        assert!(!state.set_place(&id, passed), "nothing new");
        let place = |state: &QueueState| state.entries[0].place;
        assert_eq!(place(&state), passed);

        state.claim_batch(1, Utc::now());
        assert_eq!(place(&state), None, "a run starts: its tree says anew");
        state.set_place(&id, Some(TreePlace::on(1, PlaceAt::Root)));
        state.release(std::slice::from_ref(&id), "not tried", Utc::now());
        assert_eq!(place(&state), None, "put back by no tree");

        state.claim_batch(1, Utc::now());
        state.set_place(&id, Some(TreePlace::off(PlaceAt::Alone)));
        let merged = RunOutcome::Merged {
            merged: "m1".to_string(),
            note: "landed".to_string(),
            pr: None,
        };
        state.finish(&id, merged, Utc::now());
        assert_eq!(place(&state), None);
        assert!(!state.set_place(&id, passed), "a finished entry has none");
    }

    #[test]
    fn a_requeued_run_goes_back_to_its_place_uncharged_with_no_hold() {
        let mut state = QueueState::default();
        let first = push(&mut state, "a", Some("origin"));
        push(&mut state, "b", Some("origin"));
        state.claim_next(Utc::now()).unwrap();
        let why = "main moved under it".to_string();
        let back = state
            .finish(&first, RunOutcome::Requeued(why.clone()), Utc::now())
            .unwrap();
        assert_eq!(back.status, MergeStatus::Queued);
        assert_eq!((back.attempts, back.finished_at), (0, None));
        assert_eq!(back.detail, Some(why));
        assert!(back.failure.is_none() && state.hold.is_none());
        // It keeps its place: it is claimed again first, at once.
        assert_eq!(state.claim_next(Utc::now()).unwrap().id, first);
    }

    #[test]
    fn a_batch_stops_at_an_entry_for_another_remote() {
        let mut state = QueueState::default();
        push(&mut state, "a", Some("origin"));
        push(&mut state, "b", None);
        push(&mut state, "c", Some("origin"));
        assert_eq!(branches(&state.claim_batch(4, Utc::now())), ["a"]);
    }

    #[test]
    fn a_batch_skips_parked_entries() {
        let mut state = QueueState::default();
        let parked = push(&mut state, "a", Some("origin"));
        push(&mut state, "b", Some("origin"));
        push(&mut state, "c", Some("origin"));
        state
            .entries
            .iter_mut()
            .filter(|entry| entry.id == parked)
            .for_each(|entry| entry.parked_at = Some("t1".to_string()));
        assert_eq!(branches(&state.claim_batch(4, Utc::now())), ["b", "c"]);
    }

    #[test]
    fn released_entries_go_back_uncharged_in_their_places() {
        let mut state = QueueState::default();
        for branch in ["a", "b", "c"] {
            push(&mut state, branch, Some("origin"));
        }
        let claimed = state.claim_batch(3, Utc::now());
        let first = claimed[0].id.clone();
        let rest: Vec<EntryId> = claimed[1..].iter().map(|entry| entry.id.clone()).collect();
        let merged = RunOutcome::Merged {
            merged: "m1".to_string(),
            note: "landed".to_string(),
            pr: None,
        };
        state.finish(&first, merged, Utc::now()).unwrap();
        assert_eq!(state.release(&rest, "not tried", Utc::now()), 2);
        let again = state.claim_batch(3, Utc::now());
        assert_eq!(branches(&again), ["b", "c"]);
        assert!(again.iter().all(|entry| entry.attempts == 1));
    }

    #[test]
    fn recovery_puts_back_every_entry_of_an_interrupted_batch() {
        let mut state = QueueState::default();
        for branch in ["a", "b", "c"] {
            push(&mut state, branch, Some("origin"));
        }
        state.claim_batch(3, Utc::now());
        assert!(state.recover(Utc::now(), 3).is_empty());
        let again = state.claim_batch(3, Utc::now());
        assert_eq!(branches(&again), ["a", "b", "c"]);
        assert!(again.iter().all(|entry| entry.attempts == 2));
    }
}
