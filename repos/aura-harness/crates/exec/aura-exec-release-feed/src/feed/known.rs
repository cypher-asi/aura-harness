//! What the merge queue's own history knows of past landings, which the
//! target's git history doesn't: above all each queue merge's PR number.
//! The backfill fills it in, and adds it to records backfilled without it.

use super::ReleaseFeed;
use crate::landing::Landing;
use aura_core_types::release_feed::ReleaseRecord;
use aura_exec_merge_queue::{MergeEntry, MergeStatus};
use std::collections::HashMap;
use std::sync::PoisonError;

/// A landing as the queue recorded it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Known {
    pr: Option<u64>,
    entry: Option<String>,
    branch: Option<String>,
}

impl ReleaseFeed {
    /// Remember what `entries`, the queue's entries and finished history,
    /// say of the merge commits they landed: their PR, entry and branch.
    /// Returns how many merged entries it learned.
    pub fn learn(&self, entries: &[MergeEntry]) -> usize {
        let mut known = self.known();
        let mut learned = 0;
        for entry in entries {
            let Some(commit) = entry
                .merged
                .as_deref()
                .filter(|_| entry.status == MergeStatus::Merged)
            else {
                continue;
            };
            known.insert(
                commit.to_string(),
                Known {
                    pr: entry.pr.as_ref().map(|pr| pr.number),
                    entry: Some(entry.id.to_string()),
                    branch: Some(entry.branch.clone()),
                },
            );
            learned += 1;
        }
        learned
    }

    /// `landing` with what the queue knows of its commit filled in where
    /// git said nothing.
    pub(crate) fn enriched(&self, landing: &Landing) -> Landing {
        let mut landing = landing.clone();
        if let Some(known) = self.known().get(&landing.commit) {
            landing.pr = landing.pr.or(known.pr);
            landing.entry = landing.entry.take().or_else(|| known.entry.clone());
            if landing.branch.is_none() {
                landing.branch.clone_from(&known.branch);
                landing.author = landing
                    .branch
                    .as_deref()
                    .and_then(crate::landing::author_of);
            }
        }
        landing
    }

    /// `stored` with what `landing` adds to it (a PR, entry, branch or
    /// author it lacks), or `None` when it adds nothing: so a second
    /// backfill changes nothing.
    pub(crate) fn repaired(stored: &ReleaseRecord, landing: &Landing) -> Option<ReleaseRecord> {
        let mut record = stored.clone();
        record.pr = record.pr.or(landing.pr);
        record.entry = record.entry.take().or_else(|| landing.entry.clone());
        record.branch = record.branch.take().or_else(|| landing.branch.clone());
        record.author = record.author.take().or_else(|| landing.author.clone());
        (record != *stored).then_some(record)
    }

    fn known(&self) -> std::sync::MutexGuard<'_, HashMap<String, Known>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
