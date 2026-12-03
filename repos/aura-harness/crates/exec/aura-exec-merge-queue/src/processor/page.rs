//! A page of a queue, as the QUEUE tab asks for it.

use crate::entry::{MergeEntry, MergeStatus};
use crate::error::QueueError;
use crate::state::QueueState;
use chrono::{DateTime, Duration, Utc};

/// How long a mirror's running entries are shown after it: a runner
/// polled no longer (out of reach, stopped) is not shown running on.
pub(super) const MIRROR_FRESH: Duration = Duration::minutes(2);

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

/// The entries another queue runs, as its last mirror had them.
#[derive(Debug, Clone, Default)]
pub(super) struct MirroredRuns {
    /// When they were mirrored
    pub(super) at: Option<DateTime<Utc>>,
    /// The entries it ran then
    pub(super) entries: Vec<MergeEntry>,
}

impl MirroredRuns {
    /// What the QUEUE tab shows of them: each one's branch, head and step.
    pub(super) fn shown(&self) -> Vec<(String, String, Option<crate::progress::Stage>)> {
        self.entries
            .iter()
            .map(|entry| {
                let stage = entry.stage.map(|mark| mark.stage);
                (entry.branch.clone(), entry.head.clone(), stage)
            })
            .collect()
    }
}

/// `page` with each entry `runs` runs shown as that queue runs it, when
/// they were mirrored within [`MIRROR_FRESH`] of `now`: a waiting entry
/// of the same branch and head takes the run's status, start, attempts,
/// step and detail, under its own id.
pub(super) fn with_mirrored_runs(
    mut page: QueuePage,
    runs: &MirroredRuns,
    now: DateTime<Utc>,
) -> QueuePage {
    if runs.at.is_none_or(|at| now - at > MIRROR_FRESH) {
        return page;
    }
    for run in &runs.entries {
        let waiting = page.entries.iter_mut().find(|entry| {
            entry.status == MergeStatus::Queued
                && entry.branch == run.branch
                && entry.head == run.head
        });
        if let Some(entry) = waiting {
            entry.status = MergeStatus::Running;
            entry.started_at = run.started_at;
            entry.attempts = run.attempts;
            entry.stage = run.stage;
            entry.stages.clone_from(&run.stages);
            entry.detail.clone_from(&run.detail);
        }
    }
    page
}
