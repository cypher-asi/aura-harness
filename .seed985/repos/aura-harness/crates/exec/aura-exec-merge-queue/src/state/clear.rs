//! Clearing the queue's finished history by hand
//! ([`super::QueueAction::ClearHistory`]).
//!
//! ## Invariants
//!
//! - Only finished entries leave the view: waiting, parked and running
//!   ones are never touched.
//! - Nothing is deleted. The store moves every finished entry to the
//!   history file, which only grows, and the clear records the mark the
//!   shown history starts from ([`Cleared::from`]); everything before it
//!   stays on disk. So ids keep growing after a clear, even when the
//!   queue file is later reset (`store::QueueStore::load`).
//! - The clear is recorded: who made it, when, and how many merges it
//!   cleared, kept in the queue file and shown on the QUEUE tab.
//! - A finished entry a runner sends back that finished before the clear
//!   is not taken in again ([`QueueState::cleared_away`]).

use super::{Acted, HistoryMark, QueueState, Refused};
use crate::entry::MergeEntry;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// The last clear of the finished history by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cleared {
    /// Who cleared it
    pub by: String,
    /// When
    pub at: DateTime<Utc>,
    /// How many finished merges it cleared from view
    pub merges: u64,
    /// Where the history shown starts: the history file's mark once every
    /// entry finished by then was in it. The store sets it as it saves the
    /// clear (`store::QueueStore::update_archiving`).
    pub from: HistoryMark,
}

impl QueueState {
    /// Where the history shown starts: the last clear's mark, else the
    /// start of the file.
    #[must_use]
    pub fn history_from(&self) -> HistoryMark {
        self.cleared
            .as_ref()
            .map_or_else(HistoryMark::default, |cleared| cleared.from)
    }

    /// How many entries of the history file are shown (not cleared).
    #[must_use]
    pub fn shown_history(&self) -> u64 {
        self.history.count.saturating_sub(self.history_from().count)
    }

    /// Whether `entry`, one this queue lacks, finished before the last
    /// clear, and so is not taken in again.
    #[must_use]
    pub fn cleared_away(&self, entry: &MergeEntry) -> bool {
        let Some(cleared) = &self.cleared else {
            return false;
        };
        let finished = entry.finished_at.or(entry.updated_at);
        entry.status.is_finished() && finished.is_none_or(|at| at <= cleared.at)
    }

    /// Clear every finished entry from view, asked by `by` at `now`.
    pub(super) fn clear_history(&mut self, by: &str, now: DateTime<Utc>) -> Result<Acted, Refused> {
        let merges = self.finished_count() as u64 + self.shown_history();
        if merges == 0 {
            return Err(Refused("the history is empty already".to_string()));
        }
        self.cleared = Some(Cleared {
            by: by.to_string(),
            at: now,
            merges,
            from: self.history,
        });
        let plural = if merges == 1 { "" } else { "s" };
        Ok(Acted {
            said: format!(
                "{merges} finished merge{plural} cleared from the history (by {by}); waiting and \
                 testing ones are as they were"
            ),
            entry: None,
        })
    }
}

#[cfg(test)]
mod tests;
