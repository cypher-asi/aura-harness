//! Ending a hold, and the broken target's report, once the target moves.

use super::QueueState;
use crate::report::Hold;
use chrono::{DateTime, Utc};

impl QueueState {
    /// The target's tip is `tip` at `now`: end the hold and the broken
    /// target's report when the target moved, and let the parked entries
    /// run again once it moved or the broken report's retry time came.
    /// Returns whether anything changed.
    pub fn release_hold(&mut self, tip: &str, now: DateTime<Utc>) -> bool {
        let moved = |hold: &Option<Hold>| {
            hold.as_ref()
                .and_then(|hold| hold.target_tip.as_deref())
                .is_some_and(|held_at| held_at != tip)
        };
        let mut changed = false;
        if moved(&self.hold) {
            self.hold = None;
            changed = true;
        }
        let retry = self
            .broken
            .as_ref()
            .is_some_and(|hold| now >= hold.retry_at);
        if moved(&self.broken) || retry {
            self.broken = None;
            changed = true;
        }
        for entry in &mut self.entries {
            let parked = entry.parked_at.as_deref();
            if parked.is_some_and(|at| at != tip || retry) {
                entry.parked_at = None;
                changed = true;
            }
        }
        changed
    }

    /// Whether the queue waits on the target's tip: a hold or a broken
    /// target to end, or parked entries to let go.
    #[must_use]
    pub fn waits_on_target(&self) -> bool {
        self.hold
            .as_ref()
            .is_some_and(|hold| hold.target_tip.is_some())
            || self.broken.is_some()
            || self.entries.iter().any(|entry| entry.parked_at.is_some())
    }
}
