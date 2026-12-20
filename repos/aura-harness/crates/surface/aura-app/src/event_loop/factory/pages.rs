//! How much of a repo's merge history each channel's QUEUE tab shows.
//!
//! A tab starts with the newest [`PAGE`] finished merges (and every
//! waiting or running one), and each `LoadOlderMerges` from it widens its
//! window by another page. Windows live as long as the app; they only
//! ever grow, so a tab never loses what it scrolled to.

use super::stall::RunnerLiveness;
use super::view::queue_view;
use aura_exec_merge_queue::{EntryId, MergeQueue, QueuePage};
use aura_ui::events::{HistoryClearedView, MergeQueueView};
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::sync::Mutex;

/// Finished merges a tab is sent at a time.
pub(crate) const PAGE: usize = 100;

/// Each channel's window: how many finished merges its tab shows.
#[derive(Debug, Default)]
pub(crate) struct Windows {
    shown: Mutex<HashMap<String, usize>>,
}

impl Windows {
    fn shown(&self) -> std::sync::MutexGuard<'_, HashMap<String, usize>> {
        self.shown
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// How many finished merges channel `channel_id`'s tab shows.
    pub(crate) fn of(&self, channel_id: &str) -> usize {
        self.shown().get(channel_id).copied().unwrap_or(PAGE)
    }

    /// Show channel `channel_id`'s tab another page of older merges.
    pub(crate) fn widen(&self, channel_id: &str) {
        let mut shown = self.shown();
        let window = shown.entry(channel_id.to_string()).or_insert(PAGE);
        *window = window.saturating_add(PAGE);
    }
}

/// The view each of `channels` gets of `queue`, merging into `target`,
/// at its own window, with the repo's page on GitHub for QUEUE to link
/// branches under; the queue is read once per distinct window.
pub(crate) async fn views(
    queue: &MergeQueue,
    target: &str,
    channels: Vec<String>,
    windows: &Windows,
    runner: Option<&RunnerLiveness>,
) -> Vec<(String, MergeQueueView)> {
    let top = &queue.repo().top;
    let repo = top.display().to_string();
    let web = crate::event_loop::repo::github_page(top).await;
    let leaves = queue.leaves().await;
    let mut read: HashMap<usize, MergeQueueView> = HashMap::new();
    let mut out = Vec::with_capacity(channels.len());
    for channel_id in channels {
        let window = windows.of(&channel_id);
        let view = match read.entry(window) {
            Entry::Occupied(known) => known.get().clone(),
            Entry::Vacant(slot) => {
                let page = queue.page(window).await;
                let mut view = queue_view(target, &repo, &page.entries, page.older, web.clone());
                with_waits(&mut view, &page, target, runner);
                view.live = super::live::live_views(&page, queue.feed(), chrono::Utc::now());
                view.broken = page.held;
                view.paused = page
                    .paused
                    .as_ref()
                    .map(|paused| format!("{}: {}", paused.by, paused.reason));
                view.cleared = page.cleared.as_ref().map(cleared_view);
                view.lease_released = lease_released_line(&page);
                view.leaves = leaves;
                slot.insert(view).clone()
            }
        };
        out.push((channel_id, view));
    }
    out
}

/// Say under each open entry of `view` what it waits for, as `page` of
/// the queue merging into `target` has it now, and the entry next in
/// line why no `runner` starts it when none is alive.
fn with_waits(
    view: &mut MergeQueueView,
    page: &QueuePage,
    target: &str,
    runner: Option<&RunnerLiveness>,
) {
    let now = chrono::Utc::now();
    let mut waits = aura_exec_merge_queue::waits(page, target, now);
    super::stall::explain_waits(&mut waits, page, runner, now);
    for entry in &mut view.entries {
        entry.waiting = waits.remove(&EntryId::new(entry.id.as_str()));
    }
}

/// The last clear of a queue's history as QUEUE shows it.
fn cleared_view(cleared: &aura_exec_merge_queue::Cleared) -> HistoryClearedView {
    HistoryClearedView {
        by: cleared.by.clone(),
        at: cleared.at.to_rfc3339(),
        merges: cleared.merges,
    }
}

/// Longest a lease holder's name is shown on QUEUE before it is cut.
const HOLDER_CHARS: usize = 16;

/// The newest release of the landing lease by hand in `page`, as QUEUE
/// says it, until a merge landed after it: by then it is history.
fn lease_released_line(page: &QueuePage) -> Option<String> {
    let release = page.lease_releases.last()?;
    let landed_since = page.entries.iter().any(|entry| {
        entry.status == aura_exec_merge_queue::MergeStatus::Merged
            && entry.finished_at.is_some_and(|at| at > release.at)
    });
    if landed_since {
        return None;
    }
    let mut holder: String = release.holder.chars().take(HOLDER_CHARS).collect();
    if release.holder.chars().count() > HOLDER_CHARS {
        holder.push('…');
    }
    Some(format!(
        "lease of {holder} released by {} {}: {}",
        release.by,
        release.at.format("%H:%M"),
        release.reason
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clear_shows_who_made_it_and_when() {
        let cleared = aura_exec_merge_queue::Cleared {
            by: "the user".to_string(),
            at: chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap_or_default(),
            merges: 12,
            from: aura_exec_merge_queue::HistoryMark::default(),
        };
        let view = cleared_view(&cleared);
        assert_eq!(view.by, "the user");
        assert_eq!(view.at, "2023-11-14T22:13:20+00:00");
        assert_eq!(view.merges, 12);
    }

    #[test]
    fn each_open_entry_of_the_view_says_what_it_waits_for() {
        use aura_exec_merge_queue::{MergeRequest, Origin, QueueState, QueuedPush};
        let now = chrono::Utc::now();
        let mut state = QueueState::default();
        for branch in ["aura/a", "aura/b"] {
            let push = QueuedPush {
                branch: branch.to_string(),
                head: format!("{branch}-head"),
                remote: None,
            };
            let origin = Origin::default();
            state.enqueue(MergeRequest { push, origin }, now);
        }
        state.claim_next(now);
        if let Some(running) = state.entries.first_mut() {
            running.tested_by = Some("runner:m1".to_string());
        }
        let page = QueuePage {
            entries: state.entries.clone(),
            ..QueuePage::default()
        };
        let mut view = queue_view("main", "/repo", &page.entries, 0, None);
        with_waits(&mut view, &page, "main", None);
        let said: Vec<(&str, Option<&str>)> = view
            .entries
            .iter()
            .map(|entry| (entry.id.as_str(), entry.waiting.as_deref()))
            .collect();
        assert_eq!(
            said,
            [
                ("q2", Some("next, after q1 finishes testing")),
                ("q1", Some("being built and tested on the cloud runner")),
            ]
        );
    }

    #[test]
    fn a_lease_release_shows_until_a_merge_lands_after_it() {
        use aura_exec_merge_queue::{LeaseRelease, MergeRequest, Origin, QueueState, QueuedPush};
        let at = |minute: i64| {
            chrono::DateTime::from_timestamp(1_800_000_000 + minute * 60, 0).unwrap_or_default()
        };
        let mut page = QueuePage::default();
        assert_eq!(lease_released_line(&page), None);
        page.lease_releases.push(LeaseRelease {
            by: "COO2".to_string(),
            reason: "run cut off by restart".to_string(),
            at: at(0),
            holder: "hub:5b721765-d324-4e51:32e989ef".to_string(),
            epoch: 4,
            renewed_at: at(-11),
            expires_at: at(-1),
        });
        assert_eq!(
            lease_released_line(&page).as_deref(),
            Some("lease of hub:5b721765-d32… released by COO2 08:00: run cut off by restart")
        );
        let mut state = QueueState::default();
        let push = QueuedPush {
            branch: "aura/a".to_string(),
            head: "h".to_string(),
            remote: None,
        };
        let origin = Origin::default();
        state.enqueue(MergeRequest { push, origin }, at(1));
        let claimed = state.claim_next(at(1));
        let merged = aura_exec_merge_queue::RunOutcome::Merged {
            merged: "m".to_string(),
            note: String::new(),
            pr: None,
        };
        if let Some(entry) = claimed {
            state.finish(&entry.id, merged, at(2));
        }
        assert_eq!(
            state.entries[0].status,
            aura_exec_merge_queue::MergeStatus::Merged
        );
        page.entries = state.entries;
        assert_eq!(lease_released_line(&page), None, "a landing since ends it");
    }

    #[test]
    fn a_window_starts_at_a_page_and_grows_a_page_at_a_time() {
        let windows = Windows::default();
        assert_eq!(windows.of("c1"), PAGE);
        windows.widen("c1");
        windows.widen("c1");
        assert_eq!(windows.of("c1"), 3 * PAGE);
        assert_eq!(windows.of("c2"), PAGE, "each channel its own");
    }
}
