//! A planned stop: the queue's process stops (a restart, a release, an
//! app quit) and puts its own runs back before it goes.
//!
//! ## Invariants
//!
//! - The put-back, saved to the queue file, is the clean stop's mark:
//!   its entries wait again uncharged, as a hold's do. An entry still
//!   running at the next start had no clean stop (a crash, a kill, an
//!   abort after the stop's wait) and [`QueueState::recover`] charges it.
//! - Only this queue's own runs go back: a run it only mirrors
//!   ([`crate::MergeEntry::tested_by`]) is the other queue's.

use super::QueueState;
use crate::entry::{EntryId, MergeStatus};
use chrono::{DateTime, Utc};

/// What a run put back by a planned stop says.
pub(crate) const STOPPED: &str = "stopped for a restart; queued again";

impl QueueState {
    /// Put this queue's running entries back in their places at `now`,
    /// uncharged: its process stops on purpose. Returns their ids.
    pub fn put_back_stopped(&mut self, now: DateTime<Utc>) -> Vec<EntryId> {
        let ids: Vec<EntryId> = self
            .entries
            .iter()
            .filter(|entry| entry.status == MergeStatus::Running && entry.tested_by.is_none())
            .map(|entry| entry.id.clone())
            .collect();
        self.release(&ids, STOPPED, now);
        ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{MergeRequest, Origin, QueuedPush};

    fn queued(branch: &str) -> QueueState {
        let mut state = QueueState::default();
        let request = MergeRequest {
            push: QueuedPush {
                branch: branch.to_string(),
                head: format!("h-{branch}"),
                remote: Some("origin".to_string()),
            },
            origin: Origin::default(),
        };
        state.enqueue(request, Utc::now());
        state
    }

    #[test]
    fn three_planned_stops_in_a_row_leave_the_entry_queued_uncharged() {
        let mut state = queued("a");
        for _ in 0..3 {
            assert!(state.claim_next(Utc::now()).is_some());
            assert_eq!(state.put_back_stopped(Utc::now()).len(), 1);
            assert!(state.recover(Utc::now(), 3).is_empty());
        }
        let entry = &state.entries[0];
        assert_eq!(entry.status, MergeStatus::Queued);
        assert_eq!(entry.attempts, 0);
        assert_eq!(entry.started_at, None);
        assert_eq!(entry.detail.as_deref(), Some(STOPPED));
    }

    #[test]
    fn a_mirrored_run_is_not_put_back() {
        let mut state = queued("a");
        state.claim_next(Utc::now());
        state.entries[0].tested_by = Some("runner:elsewhere".to_string());
        assert!(state.put_back_stopped(Utc::now()).is_empty());
        assert_eq!(state.entries[0].status, MergeStatus::Running);
    }

    #[test]
    fn crashes_still_count_after_planned_stops() {
        let mut state = queued("a");
        for _ in 0..3 {
            state.claim_next(Utc::now());
            state.put_back_stopped(Utc::now());
        }
        let mut failed = Vec::new();
        for _ in 0..3 {
            state.claim_next(Utc::now());
            // No put-back: the process died mid-run.
            failed = state.recover(Utc::now(), 3);
        }
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].status, MergeStatus::Failed);
        let detail = failed[0].detail.clone().unwrap_or_default();
        assert!(detail.starts_with("interrupted 3 times"), "{detail}");
    }
}
