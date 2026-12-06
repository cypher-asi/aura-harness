//! What a person or a channel's coordinator may do to the queue by hand:
//! queue a failed entry again, cancel a waiting one, move one to the
//! front, let a parked one run, pause or resume all landing, and clear
//! the finished history (`clear`).
//!
//! ## Invariants
//!
//! - An entry under test is never touched: it lands or fails on its own.
//! - Entries keep their order, but for the one moved to the front (to
//!   the front of those waiting) and the one queued again (to the end).
//! - A pause stops new runs only ([`QueueState::may_start`]); it never
//!   cuts one short. Resume clears it.
//! - Each change records who made it in the entry's detail, or in the
//!   pause.

use super::QueueState;
use crate::entry::{EntryId, MergeEntry, MergeStatus};
use crate::report::{Failure, FailureKind};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// One change made by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum QueueAction {
    /// Queue a failed entry again, at the end
    Requeue {
        /// The entry
        id: EntryId,
    },
    /// Drop a waiting entry; its branch and PR stay as they are
    Cancel {
        /// The entry
        id: EntryId,
    },
    /// Move a waiting entry to the front of those waiting
    Prioritize {
        /// The entry
        id: EntryId,
    },
    /// Let an entry parked behind a broken target run again
    Unpark {
        /// The entry
        id: EntryId,
    },
    /// Stop starting new runs until resumed
    Hold {
        /// Why, as the Queue tab shows it
        reason: String,
    },
    /// Start runs again after a hold
    Resume,
    /// Clear every finished entry from the queue's history as shown; the
    /// waiting and running ones stay, and the history file keeps them all
    /// (see `state::clear`)
    ClearHistory,
}

impl QueueAction {
    /// The entry it changes, if one.
    #[must_use]
    pub const fn id(&self) -> Option<&EntryId> {
        match self {
            Self::Requeue { id }
            | Self::Cancel { id }
            | Self::Prioritize { id }
            | Self::Unpark { id } => Some(id),
            Self::Hold { .. } | Self::Resume | Self::ClearHistory => None,
        }
    }

    /// This action on entry `to` instead.
    #[must_use]
    pub fn on(self, to: EntryId) -> Self {
        match self {
            Self::Requeue { .. } => Self::Requeue { id: to },
            Self::Cancel { .. } => Self::Cancel { id: to },
            Self::Prioritize { .. } => Self::Prioritize { id: to },
            Self::Unpark { .. } => Self::Unpark { id: to },
            other => other,
        }
    }
}

/// A hold made by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Paused {
    /// Who paused it
    pub by: String,
    /// Why
    pub reason: String,
    /// Since when
    pub since: DateTime<Utc>,
}

/// A change made by hand, done: the entry it changed, if one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Acted {
    /// What was done, in a line
    pub said: String,
    /// The entry as it is now
    pub entry: Option<MergeEntry>,
}

/// Why a change by hand was refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{0}")]
pub struct Refused(pub String);

impl QueueState {
    /// Do `action`, asked by `by`, at `now`.
    ///
    /// # Errors
    /// [`Refused`] when the entry isn't there or isn't in a state the
    /// action fits (an entry under test is never changed).
    pub fn act(
        &mut self,
        action: &QueueAction,
        by: &str,
        now: DateTime<Utc>,
    ) -> Result<Acted, Refused> {
        match action {
            QueueAction::Requeue { id } => self.requeue(id, by, now),
            QueueAction::Cancel { id } => self.cancel(id, by, now),
            QueueAction::Prioritize { id } => self.prioritize(id, by, now),
            QueueAction::Unpark { id } => self.unpark(id, by, now),
            QueueAction::Hold { reason } => Ok(self.pause(by, reason, now)),
            QueueAction::Resume => self.resume(by),
            QueueAction::ClearHistory => self.clear_history(by, now),
        }
    }

    fn position(&self, id: &EntryId) -> Result<usize, Refused> {
        self.entries
            .iter()
            .position(|entry| &entry.id == id)
            .ok_or_else(|| Refused(format!("no entry {id} in the queue")))
    }

    fn requeue(&mut self, id: &EntryId, by: &str, now: DateTime<Utc>) -> Result<Acted, Refused> {
        let at = self.position(id)?;
        let status = self.entries[at].status;
        if status != MergeStatus::Failed {
            return Err(Refused(format!(
                "{id} is {}; only a failed entry is queued again",
                label(status)
            )));
        }
        if let Some(by_merge) = &self.entries[at].superseded_by {
            return Err(Refused(format!(
                "{id} failed, but {by_merge} of its branch merged since; its old head \
                 would only land what is already there"
            )));
        }
        let mut entry = self.entries.remove(at);
        entry.status = MergeStatus::Queued;
        entry.superseded_by = None;
        entry.finished_at = None;
        entry.started_at = None;
        entry.parked_at = None;
        entry.failure = None;
        entry.attempts = 0;
        entry.tested_by = None;
        entry.place = None;
        entry.updated_at = Some(now);
        entry.detail = Some(format!("queued again by {by}"));
        self.entries.push(entry.clone());
        Ok(Acted {
            said: format!("{id} queued again, at the end"),
            entry: Some(entry),
        })
    }

    fn cancel(&mut self, id: &EntryId, by: &str, now: DateTime<Utc>) -> Result<Acted, Refused> {
        let entry = self.waiting(id)?;
        entry.status = MergeStatus::Failed;
        entry.finished_at = Some(now);
        entry.updated_at = Some(now);
        let reason = format!("cancelled by {by}; its branch and PR are as they were");
        entry.detail = Some(reason.clone());
        entry.failure = Some(Failure::new(FailureKind::Cancelled, reason));
        Ok(Acted {
            said: format!("{id} cancelled"),
            entry: Some(entry.clone()),
        })
    }

    fn prioritize(&mut self, id: &EntryId, by: &str, now: DateTime<Utc>) -> Result<Acted, Refused> {
        self.waiting(id)?;
        let at = self.position(id)?;
        let front = self
            .entries
            .iter()
            .position(|entry| entry.status == MergeStatus::Queued)
            .unwrap_or(at);
        let mut entry = self.entries.remove(at);
        entry.updated_at = Some(now);
        entry.detail = Some(format!("moved to the front by {by}"));
        self.entries.insert(front.min(at), entry.clone());
        Ok(Acted {
            said: format!("{id} is next"),
            entry: Some(entry),
        })
    }

    fn unpark(&mut self, id: &EntryId, by: &str, now: DateTime<Utc>) -> Result<Acted, Refused> {
        let entry = self.waiting(id)?;
        if entry.parked_at.is_none() {
            return Err(Refused(format!("{id} isn't parked")));
        }
        entry.parked_at = None;
        entry.updated_at = Some(now);
        entry.detail = Some(format!(
            "let run again by {by}; it parks again if the target still fails"
        ));
        Ok(Acted {
            said: format!("{id} may run again"),
            entry: Some(entry.clone()),
        })
    }

    fn pause(&mut self, by: &str, reason: &str, now: DateTime<Utc>) -> Acted {
        let reason = if reason.trim().is_empty() {
            "paused by hand".to_string()
        } else {
            reason.trim().to_string()
        };
        self.paused = Some(Paused {
            by: by.to_string(),
            reason: reason.clone(),
            since: now,
        });
        Acted {
            said: format!("the queue holds: {reason} (by {by}); a run under way finishes"),
            entry: None,
        }
    }

    fn resume(&mut self, by: &str) -> Result<Acted, Refused> {
        let Some(paused) = self.paused.take() else {
            return Err(Refused("the queue isn't held by hand".to_string()));
        };
        Ok(Acted {
            said: format!(
                "the queue goes on (held by {} for: {}; resumed by {by})",
                paused.by, paused.reason
            ),
            entry: None,
        })
    }

    /// Entry `id`, waiting (queued, parked or not).
    fn waiting(&mut self, id: &EntryId) -> Result<&mut MergeEntry, Refused> {
        let at = self.position(id)?;
        let entry = &mut self.entries[at];
        if entry.status != MergeStatus::Queued {
            return Err(Refused(format!(
                "{id} is {}; only a waiting entry can be changed this way",
                label(entry.status)
            )));
        }
        Ok(entry)
    }
}

/// How `status` reads.
const fn label(status: MergeStatus) -> &'static str {
    match status {
        MergeStatus::Queued => "waiting",
        MergeStatus::Running => "under test",
        MergeStatus::Merged => "merged",
        MergeStatus::Failed => "failed",
    }
}

#[cfg(test)]
mod tests;
