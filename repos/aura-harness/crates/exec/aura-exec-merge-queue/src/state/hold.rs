//! Ending the queue's holds when the target moves or their time comes.
//!
//! ## Invariants
//!
//! - A hold with a target tip ends once the target is at another tip.
//! - A systemic hold ([`HoldKind::Systemic`]) is made where the target's
//!   tip isn't known; it takes the first tip the processor reads after,
//!   and ends once the target moves from it, or at its retry time.
//! - An entry waiting on a hold says so in one form ([`waiting_detail`]),
//!   which is how the entries a hold took back are found again.

use super::QueueState;
use crate::entry::{MergeEntry, MergeStatus};
use crate::report::{Hold, HoldKind};
use chrono::{DateTime, Utc};

impl QueueState {
    /// The target's tip is `tip` at `now`: end the hold and the broken
    /// target's report when the target moved, and let the parked entries
    /// run again once it moved or the broken report's retry time came.
    /// A systemic hold without a tip takes `tip`. Returns whether anything
    /// changed.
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
        if let Some(hold) = self.hold.as_mut().filter(|hold| is_untipped(hold)) {
            hold.target_tip = Some(tip.to_string());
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
            .is_some_and(|hold| hold.target_tip.is_some() || is_untipped(hold))
            || self.broken.is_some()
            || self.entries.iter().any(|entry| entry.parked_at.is_some())
    }

    /// The systemic hold the queue is in, if any, with the entries waiting
    /// on it.
    #[must_use]
    pub fn systemic_hold(&self) -> Option<(Hold, Vec<MergeEntry>)> {
        let hold = self
            .hold
            .as_ref()
            .filter(|hold| hold.kind == HoldKind::Systemic)?;
        let waiting = self
            .entries
            .iter()
            .filter(|entry| waits_on(entry, hold))
            .cloned()
            .collect();
        Some((hold.clone(), waiting))
    }
}

/// What an entry waiting on `hold` says.
#[must_use]
pub fn waiting_detail(hold: &Hold) -> String {
    format!("waiting: {}", hold.reason)
}

/// Whether `entry` waits on `hold`: it is queued, saying so.
#[must_use]
pub fn waits_on(entry: &MergeEntry, hold: &Hold) -> bool {
    entry.status == MergeStatus::Queued
        && entry.detail.as_deref() == Some(waiting_detail(hold).as_str())
}

/// Whether `hold` is a systemic one still to learn the target's tip.
fn is_untipped(hold: &Hold) -> bool {
    hold.kind == HoldKind::Systemic && hold.target_tip.is_none()
}
