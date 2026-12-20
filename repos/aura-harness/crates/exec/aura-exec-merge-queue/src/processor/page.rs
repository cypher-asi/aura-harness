//! A page of a queue, as the QUEUE tab asks for it.

use crate::entry::MergeEntry;
use crate::error::QueueError;
use crate::state::QueueState;

/// A page of a queue: what [`super::MergeQueue::page`] returns.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueuePage {
    /// The entries, oldest first
    pub entries: Vec<MergeEntry>,
    /// Finished entries older than these
    pub older: u64,
    /// Why the queue holds or the target is broken, when it is
    pub held: Option<String>,
    /// The hold itself: the broken target first, else the queue's hold
    pub hold: Option<crate::report::Hold>,
    /// A hold made by hand, while one is
    pub paused: Option<crate::state::Paused>,
    /// The last clear of the finished history by hand, if one
    pub cleared: Option<crate::state::Cleared>,
    /// What the processor that lands it found the last time it looked
    /// for work ([`super::ClaimNote`])
    pub claims: Option<super::ClaimNote>,
    /// The landing lease releases made by hand, oldest first
    pub lease_releases: Vec<crate::state::LeaseRelease>,
}

impl super::MergeQueue {
    /// `page` with each running entry's steps so far, from the feed,
    /// where the entry has none of its own (a mirrored one brings its
    /// runner's).
    pub(super) fn with_live_stages(&self, mut page: QueuePage) -> QueuePage {
        let running = page
            .entries
            .iter_mut()
            .filter(|entry| entry.status == crate::MergeStatus::Running && entry.stages.is_empty());
        for entry in running {
            entry.stages = self.inner.feed.marks(&entry.id);
        }
        page
    }
}

/// `page` with `state`'s holds: the broken target or the queue's own
/// hold, the hold made by hand, and the line saying why it holds; and
/// its last clear.
pub(super) fn with_holds(mut page: QueuePage, state: &QueueState) -> QueuePage {
    page.hold = state.broken.clone().or_else(|| state.hold.clone());
    page.paused = state.paused.clone();
    page.cleared = state.cleared.clone();
    page.lease_releases = state.lease_releases.clone();
    page.held = page
        .hold
        .as_ref()
        .map(|hold| hold.reason.clone())
        .or_else(|| {
            page.paused
                .as_ref()
                .map(|paused| format!("held by {}: {}", paused.by, paused.reason))
        });
    page
}

/// Drop from `archived` (newest first) each entry the queue file's
/// `entries` hold too, and each older copy of one archived again: the
/// same id at the same head. A hub that took archived landings back in
/// from its runner, before [`QueueState::archived_away`], archived them
/// again, so its history holds copies; each is listed once.
fn drop_copies(archived: &mut Vec<MergeEntry>, entries: &[MergeEntry]) {
    let mut seen: std::collections::HashSet<(String, String)> = entries
        .iter()
        .map(|entry| (entry.id.to_string(), entry.head.clone()))
        .collect();
    archived.retain(|entry| seen.insert((entry.id.to_string(), entry.head.clone())));
}

/// The page of `state` with its newest `finished` finished entries,
/// reading older ones with `history(skip, take)` (newest first) from
/// those shown since the last clear.
pub(super) fn page_of(
    state: &QueueState,
    finished: usize,
    history: impl FnOnce(u64, usize) -> Result<Vec<MergeEntry>, QueueError>,
) -> Result<QueuePage, QueueError> {
    let in_state = state.finished_count();
    let mut drop = in_state.saturating_sub(finished);
    let mut entries: Vec<MergeEntry> = state
        .entries
        .iter()
        .filter(|entry| {
            if drop > 0 && entry.status.is_finished() {
                drop -= 1;
                return false;
            }
            true
        })
        .cloned()
        .collect();
    let wanted = finished.saturating_sub(in_state);
    let mut archived = if wanted > 0 {
        history(0, wanted)?
    } else {
        Vec::new()
    };
    let shown = in_state.min(finished) as u64 + archived.len() as u64;
    let older = (in_state as u64 + state.shown_history()).saturating_sub(shown);
    drop_copies(&mut archived, &entries);
    archived.reverse();
    archived.append(&mut entries);
    Ok(QueuePage {
        entries: archived,
        older,
        held: None,
        hold: None,
        paused: None,
        cleared: None,
        claims: None,
        lease_releases: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::entry::{MergeRequest, Origin, QueuedPush};
    use crate::state::RunOutcome;
    use chrono::Utc;

    fn landed(state: &mut QueueState, branch: &str) -> MergeEntry {
        let now = Utc::now();
        state.enqueue(
            MergeRequest {
                push: QueuedPush {
                    branch: branch.to_string(),
                    head: format!("{branch}1"),
                    remote: None,
                },
                origin: Origin::default(),
            },
            now,
        );
        let id = state.claim_next(now).unwrap().id;
        let merged = RunOutcome::Merged {
            merged: "m".to_string(),
            note: String::new(),
            pr: None,
        };
        state.finish(&id, merged, now).unwrap()
    }

    #[test]
    fn copies_in_the_history_are_listed_once() {
        let mut state = QueueState::default();
        let a = landed(&mut state, "a");
        let b = landed(&mut state, "b");
        // `a` was archived twice, and `b` once while the file holds it too.
        state.entries.retain(|entry| entry.id == b.id);
        state.history.count = 3;
        let history = [b.clone(), a.clone(), a.clone()];
        let page = page_of(&state, 10, |_, take| {
            Ok(history.iter().take(take).cloned().collect())
        })
        .unwrap();
        let ids: Vec<&str> = page.entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, [a.id.as_str(), b.id.as_str()]);
    }
}
