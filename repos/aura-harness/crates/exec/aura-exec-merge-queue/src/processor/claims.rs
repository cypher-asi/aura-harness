//! What the processor's loop found the last time it looked for work: a
//! queue that has an entry next in line and starts no run says why
//! ([`crate::waits`]), rather than `next in line` for good.
//!
//! ## Invariants
//!
//! - Every turn of the loop notes what it found ([`ClaimState`]), with
//!   when it looked (`at`) and since when it has found the same
//!   (`since`). A loop that stopped turning leaves `at` behind, which is
//!   how a reader tells a wedged loop from one that waits on purpose.
//! - The note lives in memory only: a new process has none until its
//!   loop turns once.
//! - A hub that follows a cloud runner shows the runner's note, as the
//!   runner's page brings it ([`MergeQueue::mirror_claims`]), not its
//!   own, which only says the runner holds the lease. It shows its own
//!   again once it lands itself.

use super::MergeQueue;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// What the processor's loop found the last time it looked for work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ClaimState {
    /// Another process holds this queue's lock and runs it
    Locked,
    /// This queue's lock couldn't be taken
    LockFailed {
        /// Why
        error: String,
    },
    /// Another queue holds the landing lease
    LeaseHeld {
        /// Its owner
        holder: String,
        /// When it runs out unless renewed
        until: DateTime<Utc>,
    },
    /// The landing lease couldn't be read or written
    LeaseUnknown {
        /// Why
        error: String,
    },
    /// The lease is free, but this queue may not take it (a hub whose
    /// cloud runner lands)
    Standby,
    /// The queue's GitHub login is refused
    LoginRefused,
    /// A drain holds: no step starts until it ends
    Drained,
    /// A step is under way: claiming an entry, or running it
    Stepping,
    /// It looked and found nothing it could start
    NothingToStart,
    /// Its last step failed
    Failed {
        /// Why
        error: String,
    },
}

impl ClaimState {
    /// Its name, as `queue_status` says it.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Locked => "locked",
            Self::LockFailed { .. } => "lock_failed",
            Self::LeaseHeld { .. } => "lease_held",
            Self::LeaseUnknown { .. } => "lease_unknown",
            Self::Standby => "standby",
            Self::LoginRefused => "login_refused",
            Self::Drained => "drained",
            Self::Stepping => "stepping",
            Self::NothingToStart => "nothing_to_start",
            Self::Failed { .. } => "failed",
        }
    }

    /// Why an entry next in line doesn't start, as this state says; `None`
    /// when the state doesn't keep it from starting.
    #[must_use]
    pub fn blocks(&self) -> Option<String> {
        Some(match self {
            Self::Locked => "another process holds this queue's lock".to_string(),
            Self::LockFailed { error } => format!("the queue's lock can't be taken: {error}"),
            Self::LeaseHeld { holder, until } => format!(
                "the landing lease is held by {holder} until {} UTC, free to take from {} UTC \
                 unless renewed",
                until.format("%H:%M"),
                (*until + crate::lease::LeaseTimes::default().skew).format("%H:%M")
            ),
            Self::LeaseUnknown { error } => {
                format!("the landing lease can't be read: {error}")
            }
            Self::Standby => "the landing lease is free, but no runner has taken it".to_string(),
            Self::LoginRefused => "the queue's GitHub login is refused".to_string(),
            Self::Drained => "the queue is drained for an update".to_string(),
            Self::Failed { error } => format!("its last step failed: {error}"),
            Self::Stepping | Self::NothingToStart => return None,
        })
    }
}

/// The processor's latest look for work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimNote {
    /// What it found
    pub state: ClaimState,
    /// When it last looked
    pub at: DateTime<Utc>,
    /// Since when it has found the same
    pub since: DateTime<Utc>,
}

impl ClaimNote {
    /// `note` noted again at `now` with `state`: `since` moves only when
    /// the state changed.
    #[must_use]
    pub fn next(note: Option<&Self>, state: ClaimState, now: DateTime<Utc>) -> Self {
        let since = note
            .filter(|note| note.state == state)
            .map_or(now, |note| note.since);
        Self {
            state,
            at: now,
            since,
        }
    }
}

/// The queue's own note and the one mirrored from its runner.
#[derive(Debug, Default)]
pub(super) struct Claims {
    own: Mutex<Option<ClaimNote>>,
    /// The runner's, while a hub follows one: `Some(None)` from a runner
    /// that sends none
    mirrored: Mutex<Option<Option<ClaimNote>>>,
}

impl MergeQueue {
    /// The loop found `state` now.
    pub(super) fn note_claim(&self, state: ClaimState) {
        let mut own = lock(&self.inner.claims.own);
        *own = Some(ClaimNote::next(own.as_ref(), state, Utc::now()));
    }

    /// What the processor that lands this queue found the last time it
    /// looked for work: the cloud runner's while this queue follows one,
    /// else its own loop's. `None` before it looked.
    #[must_use]
    pub fn claim_note(&self) -> Option<ClaimNote> {
        if let Some(mirrored) = lock(&self.inner.claims.mirrored).clone() {
            return mirrored;
        }
        lock(&self.inner.claims.own).clone()
    }

    /// The runner this queue follows found `note` (`None`: a runner that
    /// doesn't say); [`Self::own_claims`] ends it.
    pub fn mirror_claims(&self, note: Option<ClaimNote>) {
        *lock(&self.inner.claims.mirrored) = Some(note);
    }

    /// This queue lands itself again: its own loop's note is the one.
    pub fn own_claims(&self) {
        *lock(&self.inner.claims.mirrored) = None;
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(minute: u32) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(&format!("2026-12-10T10:{minute:02}:00Z"))
            .map(|at| at.with_timezone(&Utc))
            .unwrap_or_default()
    }

    #[test]
    fn since_moves_only_when_the_state_changes() {
        let first = ClaimNote::next(None, ClaimState::Standby, at(1));
        let again = ClaimNote::next(Some(&first), ClaimState::Standby, at(5));
        assert_eq!((again.since, again.at), (at(1), at(5)));
        let other = ClaimNote::next(Some(&again), ClaimState::Drained, at(6));
        assert_eq!((other.since, other.at), (at(6), at(6)));
    }

    #[test]
    fn only_states_that_keep_an_entry_waiting_say_why() {
        let held = ClaimState::LeaseHeld {
            holder: "hub:x".to_string(),
            until: at(20),
        };
        assert_eq!(
            held.blocks().as_deref(),
            Some("the landing lease is held by hub:x until 10:20 UTC, free to take from 10:22 UTC unless renewed")
        );
        assert_eq!(ClaimState::Stepping.blocks(), None);
        assert_eq!(ClaimState::NothingToStart.blocks(), None);
        let failed = ClaimState::Failed {
            error: "disk full".to_string(),
        };
        assert_eq!(
            failed.blocks().as_deref(),
            Some("its last step failed: disk full")
        );
    }

    #[test]
    fn a_note_survives_the_wire() {
        let note = ClaimNote::next(
            None,
            ClaimState::LeaseUnknown {
                error: "timed out".to_string(),
            },
            at(3),
        );
        let json = serde_json::to_string(&note).unwrap_or_default();
        assert!(json.contains("\"kind\":\"lease_unknown\""), "{json}");
        let back: Option<ClaimNote> = serde_json::from_str(&json).ok();
        assert_eq!(back, Some(note));
    }
}
