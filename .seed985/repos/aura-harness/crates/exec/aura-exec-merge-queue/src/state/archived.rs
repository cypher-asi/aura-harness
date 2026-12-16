//! Keeping archived entries archived when a cloud runner sends them
//! back. The hub keeps its newest finished entries in the queue file
//! (`Limits::keep_finished`) and asks the runner for its newest finished
//! ones too; the two sets differ (the hub has superseded copies the
//! runner lacks, and archives in queue order), so the runner's page
//! often holds entries the hub has archived. Taken in again, each would
//! be listed twice (once from the history file, once from the queue
//! file), and archived again on the next change, so the history file
//! would grow a copy every poll.
//!
//! ## Invariants
//!
//! - [`QueueState::archived_through`] only moves forward: it is when the
//!   newest entry ever archived finished.
//! - A finished entry this queue lacks that finished at or before it is
//!   not taken in again ([`QueueState::archived_away`]), as one cleared
//!   away isn't. One this queue still has is matched and followed first,
//!   so the mark never hides an entry the queue file holds.

use super::QueueState;
use crate::entry::MergeEntry;

impl QueueState {
    /// Move [`Self::archived_through`] past every entry of `taken`, just
    /// archived.
    pub(super) fn note_archived(&mut self, taken: &[MergeEntry]) {
        let newest = taken
            .iter()
            .filter_map(|entry| entry.finished_at.or(entry.updated_at))
            .max();
        self.archived_through = self.archived_through.max(newest);
    }

    /// Whether `entry`, one this queue lacks, finished no later than the
    /// newest entry archived, and so is history here already.
    #[must_use]
    pub fn archived_away(&self, entry: &MergeEntry) -> bool {
        let Some(through) = self.archived_through else {
            return false;
        };
        let finished = entry.finished_at.or(entry.updated_at);
        entry.status.is_finished() && finished.is_some_and(|at| at <= through)
    }
}

#[cfg(test)]
mod tests;
