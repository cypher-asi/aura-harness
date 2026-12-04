//! `queue_status`: a coordinator's read-only view of its channel's merge
//! queue, the data its QUEUE tab shows ([`super::super::factory`]), with
//! how each run under test is doing ([`live`]).

pub(crate) mod live;

use aura_exec_merge_queue::{HoldKind, MergeEntry, MergeStatus, QueuePage};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};

/// Entries `queue_status` lists when it is asked for no `limit`.
pub(crate) const DEFAULT_LIMIT: usize = 30;
/// Most entries it lists.
pub(crate) const MAX_LIMIT: usize = 200;
/// Landings listed under `recent_landings`.
const RECENT_LANDINGS: usize = 10;
/// Failing tests named per failed entry.
const FAILING_TESTS: usize = 3;
/// Characters of a failure's output kept.
const EXCERPT_CHARS: usize = 400;

/// What `queue_status` was asked for.
#[derive(Debug, Clone, Default)]
pub(crate) struct QueueQuery {
    /// Only entries that changed at or after this
    pub since: Option<DateTime<Utc>>,
    /// Only entries in this state (`queued`, `testing`, `landed`,
    /// `failed`, `superseded`, `parked`)
    pub state: Option<String>,
    /// Most entries listed
    pub limit: usize,
}

/// How `entry` stands, in the words the coordinator reads.
#[must_use]
pub(crate) fn state_of(entry: &MergeEntry) -> &'static str {
    match entry.status {
        MergeStatus::Queued if entry.parked_at.is_some() => "parked",
        MergeStatus::Queued => "queued",
        MergeStatus::Running => "testing",
        MergeStatus::Merged => "landed",
        // A later merge of its branch fixed or replaced it: nothing to do.
        MergeStatus::Failed if !entry.is_open_failure() => "superseded",
        MergeStatus::Failed => "failed",
    }
}

/// When `entry` last changed.
fn changed_at(entry: &MergeEntry) -> DateTime<Utc> {
    entry
        .updated_at
        .or(entry.finished_at)
        .or(entry.started_at)
        .unwrap_or(entry.enqueued_at)
}

/// The first 8 characters of `sha`.
fn short(sha: &str) -> String {
    sha.chars().take(8).collect()
}

/// Since when `entry` has been under test, and for how many whole minutes
/// at `now`; `None` unless it is.
fn testing_for(entry: &MergeEntry, now: DateTime<Utc>) -> Option<(DateTime<Utc>, i64)> {
    if entry.status != MergeStatus::Running {
        return None;
    }
    let since = entry.started_at?;
    Some((since, (now - since).num_minutes().max(0)))
}

/// `entry` as `queue_status` lists it at `now`.
#[must_use]
pub(crate) fn entry_json(entry: &MergeEntry, now: DateTime<Utc>) -> Value {
    let testing = testing_for(entry, now);
    let failure = entry.failure.as_ref().map(|failure| {
        json!({
            "reason": failure.reason,
            "tests": failure.tests.iter().take(FAILING_TESTS).collect::<Vec<_>>(),
            "files": failure.files,
            "excerpt": failure
                .excerpt
                .as_deref()
                .map(|text| text.chars().take(EXCERPT_CHARS).collect::<String>()),
        })
    });
    json!({
        "id": entry.id.to_string(),
        "pr": entry.pr.as_ref().map(|pr| json!({"number": pr.number, "url": pr.url})),
        "branch": entry.branch,
        "owner": entry.origin.agent_name,
        "state": state_of(entry),
        "queued_at": entry.enqueued_at.to_rfc3339(),
        "finished_at": entry.finished_at.map(|at| at.to_rfc3339()),
        "testing_since": testing.map(|(since, _)| since.to_rfc3339()),
        "testing_minutes": testing.map(|(_, minutes)| minutes),
        "tested_on": crate::event_loop::factory::view::tested_on(entry),
        "merged": entry.merged.as_deref().map(short),
        "detail": entry.detail,
        "failure": failure,
    })
}

/// The queue of `target` in the repo folder `repo` as `page` holds it,
/// filtered and cut by `query`: newest first, each open entry with what
/// it waits for (`waiting_for`), with the entries under test and how
/// long they have been, the broken target and the recent landings, at
/// `now`.
#[must_use]
pub(crate) fn queue_status(
    target: &str,
    repo: &str,
    page: &QueuePage,
    query: &QueueQuery,
    now: DateTime<Utc>,
) -> Value {
    let mut newest: Vec<&MergeEntry> = page.entries.iter().collect();
    newest.sort_by_key(|entry| std::cmp::Reverse(changed_at(entry)));
    let matching: Vec<&MergeEntry> = newest
        .iter()
        .copied()
        .filter(|entry| query.since.is_none_or(|since| changed_at(entry) >= since))
        .filter(|entry| {
            query
                .state
                .as_deref()
                .is_none_or(|state| state_of(entry) == state)
        })
        .collect();
    let limit = query.limit.clamp(1, MAX_LIMIT);
    let waits = aura_exec_merge_queue::waits(page, target, now);
    let recent: Vec<Value> = newest
        .iter()
        .filter(|entry| entry.status == MergeStatus::Merged)
        .take(RECENT_LANDINGS)
        .map(|entry| {
            json!({
                "id": entry.id.to_string(),
                "pr": entry.pr.as_ref().map(|pr| pr.number),
                "owner": entry.origin.agent_name,
                "merged": entry.merged.as_deref().map(short),
                "finished_at": entry.finished_at.map(|at| at.to_rfc3339()),
            })
        })
        .collect();
    json!({
        "target": target,
        "repo": repo,
        "broken": broken_json(page),
        "held": held_line(page),
        "paused": page.paused.as_ref().map(|paused| json!({
            "by": paused.by,
            "reason": paused.reason,
            "since": paused.since.to_rfc3339(),
        })),
        "testing": testing_json(page, now),
        "entries": matching.iter().take(limit).map(|entry| {
            let mut listed = entry_json(entry, now);
            listed["waiting_for"] = json!(waits.get(&entry.id));
            listed
        }).collect::<Vec<_>>(),
        "more": matching.len().saturating_sub(limit),
        "older_archived": page.older,
        "recent_landings": recent,
    })
}

/// Why no run starts, broken target aside: the hold made by hand
/// (`queue_hold`), which only a resume ends, else the queue's own hold.
fn held_line(page: &QueuePage) -> Option<String> {
    if let Some(paused) = &page.paused {
        return Some(format!("held by {}: {}", paused.by, paused.reason));
    }
    page.hold
        .as_ref()
        .filter(|hold| hold.kind != HoldKind::TargetBroken)
        .map(|hold| hold.reason.clone())
}

/// The entries under test in `page`, whether they are a batch, and since
/// when and for how many minutes the oldest has been tested at `now`.
fn testing_json(page: &QueuePage, now: DateTime<Utc>) -> Value {
    let testing: Vec<String> = page
        .entries
        .iter()
        .filter(|entry| entry.status == MergeStatus::Running)
        .map(|entry| entry.id.to_string())
        .collect();
    let oldest = page
        .entries
        .iter()
        .filter_map(|entry| testing_for(entry, now))
        .min_by_key(|(since, _)| *since);
    json!({
        "entries": testing,
        "batch": testing.len() > 1,
        "since": oldest.map(|(since, _)| since.to_rfc3339()),
        "minutes": oldest.map(|(_, minutes)| minutes),
    })
}

/// The broken target `page` holds, if any.
fn broken_json(page: &QueuePage) -> Option<Value> {
    let hold = page
        .hold
        .as_ref()
        .filter(|hold| hold.kind == HoldKind::TargetBroken)?;
    Some(json!({
        "reason": hold.reason,
        "tip": hold.target_tip.as_deref().map(short),
        "tests": hold.tests.iter().take(FAILING_TESTS).collect::<Vec<_>>(),
        "suspects": hold
            .suspects
            .iter()
            .map(|suspect| json!({"sha": short(&suspect.sha), "author": suspect.author, "subject": suspect.subject}))
            .collect::<Vec<_>>(),
    }))
}
