//! A repo's merge queue as the QUEUE tab shows it.

use aura_exec_merge_queue::tree::{PlaceAt, TreePlace};
use aura_exec_merge_queue::{short_sha, MergeEntry, MergeStatus, ShippedFrom};
use aura_ui::events::{
    EntryCommitView, EntryTodoView, MergeEntryView, MergeQueueView, MergeStateView, TreeAtView,
    TreePlaceView,
};

/// The view of `entries` (oldest first) of the queue of the repo at
/// `repo`, merging into `target`, with `older` finished merges not in
/// them and the repo's page on GitHub, `web`: newest queued first
/// ([`newest_queued_first`]), each open entry with the work it overlaps
/// ([`super::overlap::entry_overlaps`]).
pub(crate) fn queue_view(
    target: &str,
    repo: &str,
    entries: &[MergeEntry],
    older: u64,
    web: Option<String>,
) -> MergeQueueView {
    let mut overlaps = super::overlap::entry_overlaps(entries, repo);
    let mut newest: Vec<&MergeEntry> = entries.iter().collect();
    newest.sort_by(|a, b| newest_queued_first(a, b));
    let entries = newest
        .into_iter()
        .map(|entry| {
            let mut view = entry_view(entry);
            view.overlaps = overlaps.remove(&entry.id).unwrap_or_default();
            view
        })
        .collect();
    MergeQueueView {
        target: target.to_string(),
        repo: repo.to_string(),
        entries,
        older,
        web,
        broken: None,
        paused: None,
        cleared: None,
        lease_released: None,
        runner: None,
        live: Vec::new(),
        runner_heard: None,
        leaves: 0,
    }
}

/// QUEUE's order: newest queued first, the higher id first on a tie, so
/// the newest entry is always on top and nothing moves when an entry is
/// claimed, put back by a batch that split, started, retried or landed:
/// only a new entry comes in, on top. The coordinator's `queue_status`
/// lists by last change instead ([`MergeEntry::changed_at`]).
pub(crate) fn newest_queued_first(a: &MergeEntry, b: &MergeEntry) -> std::cmp::Ordering {
    b.enqueued_at
        .cmp(&a.enqueued_at)
        .then_with(|| b.id.seq().cmp(&a.id.seq()))
        .then_with(|| b.id.cmp(&a.id))
}

/// Where `entry` is or was tested: the machine of the runner that tested
/// it (kept once that run finished), else this computer once it ran here.
pub(crate) fn tested_on(entry: &MergeEntry) -> Option<String> {
    match entry.tested_by.as_deref() {
        Some(by) => Some(by.strip_prefix("runner:").unwrap_or(by).to_string()),
        None => entry.started_at.map(|_| THIS_COMPUTER.to_string()),
    }
}

/// Where a merge the hub tests itself is tested.
pub(crate) const THIS_COMPUTER: &str = "this computer";

fn entry_view(entry: &MergeEntry) -> MergeEntryView {
    MergeEntryView {
        id: entry.id.to_string(),
        branch: entry.branch.clone(),
        head: entry.short_head().to_string(),
        agent: entry.origin.agent_name.clone(),
        state: state_view(entry),
        queued_at: entry.enqueued_at.to_rfc3339(),
        started_at: entry.started_at.map(|at| at.to_rfc3339()),
        finished_at: entry.finished_at.map(|at| at.to_rfc3339()),
        changed_at: Some(entry.changed_at().to_rfc3339()),
        attempts: entry.attempts,
        detail: entry.detail.clone(),
        merged: entry
            .merged
            .as_deref()
            .map(|sha| short_sha(sha).to_string()),
        overlaps: Vec::new(),
        failing_tests: entry
            .failure
            .as_ref()
            .map(|failure| failure.tests.clone())
            .unwrap_or_default(),
        failure_excerpt: entry.failure.as_ref().and_then(failure_excerpt),
        pr_node: entry.pr.as_ref().and_then(|pr| pr.node_id.clone()),
        commit_node: entry.commit_node.clone(),
        pr: entry.pr.as_ref().map(|pr| pr.url.clone()),
        parked: entry.parked_at.is_some(),
        found_on_github: entry.origin.found_on_github,
        waiting: None,
        tested_on: tested_on(entry),
        channel: entry.origin.channel.clone(),
        place: place_view(entry),
        commits: commit_views(entry),
        commit_count: entry.commits.total,
        todos: todo_views(entry),
        shipped_from: entry.origin.shipped_from.map(placement_view),
    }
}

/// Where an entry's agent ran when it shipped, as the UI names places.
const fn placement_view(from: ShippedFrom) -> aura_ui::host::PlacementView {
    match from {
        ShippedFrom::Local => aura_ui::host::PlacementView::Local,
        ShippedFrom::Cloud => aura_ui::host::PlacementView::Cloud,
    }
}

/// The commits `entry`'s push recorded, as its card lists them.
fn commit_views(entry: &MergeEntry) -> Vec<EntryCommitView> {
    (entry.commits.shown.iter())
        .map(|commit| EntryCommitView {
            sha: commit.sha.clone(),
            subject: commit.subject.clone(),
        })
        .collect()
}

/// The todos `entry`'s push linked, as its card lists them.
fn todo_views(entry: &MergeEntry) -> Vec<EntryTodoView> {
    (entry.origin.todos.iter())
        .map(|todo| EntryTodoView {
            list: todo.list.clone(),
            id: todo.id.clone(),
            text: todo.text.clone(),
        })
        .collect()
}

/// Where the queue's tree of checks has `entry`, while it waits or runs:
/// a finished entry has no place, and neither has one a newer queue put
/// somewhere this build does not know.
fn place_view(entry: &MergeEntry) -> Option<TreePlaceView> {
    if !matches!(entry.status, MergeStatus::Queued | MergeStatus::Running) {
        return None;
    }
    let TreePlace { leaf, at } = entry.place?;
    let at = match at {
        PlaceAt::Waiting => TreeAtView::Waiting,
        PlaceAt::Checking => TreeAtView::Checking,
        PlaceAt::Narrowing => TreeAtView::Narrowing,
        PlaceAt::Passed => TreeAtView::Passed,
        PlaceAt::Root => TreeAtView::Root,
        PlaceAt::Alone => TreeAtView::Alone,
        PlaceAt::Unknown => return None,
    };
    Some(TreePlaceView { leaf, at })
}

/// What a failure's QUEUE block shows under its tests: their output, or
/// the files that conflicted.
fn failure_excerpt(failure: &aura_exec_merge_queue::Failure) -> Option<String> {
    failure.excerpt.clone().or_else(|| {
        (!failure.files.is_empty()).then(|| format!("Conflicts in {}", failure.files.join(", ")))
    })
}

/// `entry`'s state as the QUEUE tab shows it: a failure a later merge of
/// its branch superseded shows as such, not as a failure to fix.
fn state_view(entry: &MergeEntry) -> MergeStateView {
    if entry.status == MergeStatus::Failed && !entry.is_open_failure() {
        return MergeStateView::Superseded;
    }
    match entry.status {
        MergeStatus::Queued => MergeStateView::Queued,
        MergeStatus::Running => MergeStateView::Running,
        MergeStatus::Merged => MergeStateView::Merged,
        MergeStatus::Failed => MergeStateView::Failed,
    }
}

#[cfg(test)]
mod tests;
