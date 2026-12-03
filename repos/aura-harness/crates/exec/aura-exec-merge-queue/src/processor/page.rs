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
    archived.reverse();
    archived.append(&mut entries);
    Ok(QueuePage {
        entries: archived,
        older,
        held: None,
        hold: None,
        paused: None,
        cleared: None,
    })
}
