//! Entries a lane gives back ([`crate::lanes`]): merged on a lane whose
//! merges were dropped when it was rebuilt on its parent's tip, they wait
//! to land on it again. The one change a finished entry ever sees.

use super::QueueState;
use crate::entry::{EntryId, MergeStatus};
use chrono::{DateTime, Utc};

impl QueueState {
    /// Put the merged entries `ids` back in their places at `now`, saying
    /// `why`; returns the ids that went back. An entry whose branch has a
    /// newer push queued stays merged: that push is what lands next.
    pub fn reopen(&mut self, ids: &[EntryId], why: &str, now: DateTime<Utc>) -> Vec<EntryId> {
        let mut reopened = Vec::new();
        for at in 0..self.entries.len() {
            let entry = &self.entries[at];
            if !ids.contains(&entry.id) || entry.status != MergeStatus::Merged {
                continue;
            }
            let newer = self
                .entries
                .iter()
                .any(|other| other.branch == entry.branch && other.status == MergeStatus::Queued);
            if newer {
                continue;
            }
            let entry = &mut self.entries[at];
            entry.status = MergeStatus::Queued;
            entry.merged = None;
            entry.finished_at = None;
            entry.failure = None;
            entry.updated_at = Some(now);
            entry.detail = Some(why.to_string());
            reopened.push(entry.id.clone());
        }
        reopened
    }
}

#[cfg(test)]
mod tests {
    use crate::entry::{EntryId, MergeRequest, MergeStatus, Origin, QueuedPush};
    use crate::state::{QueueState, RunOutcome};
    use chrono::Utc;

    fn push(state: &mut QueueState, branch: &str, head: &str) -> EntryId {
        let request = MergeRequest {
            push: QueuedPush {
                branch: branch.to_string(),
                head: head.to_string(),
                remote: Some("origin".to_string()),
            },
            origin: Origin::default(),
        };
        state.enqueue(request, Utc::now()).id().clone()
    }

    fn land(state: &mut QueueState) -> EntryId {
        let entry = state.claim_next(Utc::now()).expect("one waits");
        let merged = RunOutcome::Merged {
            merged: format!("m-{}", entry.id),
            note: "merged".to_string(),
            pr: None,
        };
        state.finish(&entry.id, merged, Utc::now());
        entry.id
    }

    #[test]
    fn merged_entries_go_back_in_their_places_unless_a_newer_push_waits() {
        let mut state = QueueState::default();
        let a = push(&mut state, "aura/a-ABC1", "a1");
        let b = push(&mut state, "aura/b-ABC2", "b1");
        land(&mut state);
        land(&mut state);
        let later = push(&mut state, "aura/b-ABC2", "b2");
        let c = push(&mut state, "aura/c-ABC3", "c1");

        let back = state.reopen(&[a.clone(), b.clone()], "the lane was rebuilt", Utc::now());

        assert_eq!(back, vec![a.clone()]);
        let next = state.claim_next(Utc::now()).expect("one waits");
        assert_eq!(next.id, a, "the oldest goes first again");
        assert_eq!(next.merged, None);
        let find = |id: &EntryId| state.entries.iter().find(|e| &e.id == id).unwrap().status;
        assert_eq!(find(&b), MergeStatus::Merged, "its newer push lands next");
        assert_eq!(find(&later), MergeStatus::Queued);
        assert_eq!(find(&c), MergeStatus::Queued);
    }
}
