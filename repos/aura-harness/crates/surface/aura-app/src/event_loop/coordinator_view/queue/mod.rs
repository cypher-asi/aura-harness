//! `queue_status`: a coordinator's read-only view of its channel's merge
//! queue, the data its QUEUE tab shows ([`super::super::factory`]), with
//! how each run under test is doing ([`live`]) and the queue's record of
//! its recent runs ([`runs`]).

pub(crate) mod live;
pub(crate) mod runs;

use crate::event_loop::factory::stall::{explain_waits, processor_json, RunnerLiveness};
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

/// A queue as `queue_status` reads it: the branch it merges into, the
/// repo folder's name, its page and its cloud runner, when it has one.
pub(crate) struct QueueRead<'a> {
    pub target: &'a str,
    pub repo: &'a str,
    pub page: &'a QueuePage,
    pub runner: Option<&'a RunnerLiveness>,
}

/// The queue `read` as its page holds it, filtered and cut by `query`:
/// newest first, each open entry with what it waits for (`waiting_for`),
/// with the entries under test and how long they have been, the broken
/// target, the recent landings, whether its runner is alive (`runner`)
/// and what its processor found when it last looked for work
/// (`processor`), at `now`.
#[must_use]
pub(crate) fn queue_status(read: &QueueRead<'_>, query: &QueueQuery, now: DateTime<Utc>) -> Value {
    let (target, repo, page) = (read.target, read.repo, read.page);
    let mut newest: Vec<&MergeEntry> = page.entries.iter().collect();
    newest.sort_by_key(|entry| std::cmp::Reverse(entry.changed_at()));
    let matching: Vec<&MergeEntry> = newest
        .iter()
        .copied()
        .filter(|entry| query.since.is_none_or(|since| entry.changed_at() >= since))
        .filter(|entry| {
            query
                .state
                .as_deref()
                .is_none_or(|state| state_of(entry) == state)
        })
        .collect();
    let limit = query.limit.clamp(1, MAX_LIMIT);
    let mut waits = aura_exec_merge_queue::waits(page, target, now);
    explain_waits(&mut waits, page, read.runner, now);
    json!({
        "target": target,
        "repo": repo,
        "broken": broken_json(page),
        "held": held_line(page),
        "hold": hold_json(page),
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
        "recent_landings": recent_landings(&newest),
        "runner": read.runner.map(RunnerLiveness::json),
        "processor": processor_json(page.claims.as_ref()),
        "lease_released": page.lease_releases.last().map(super::lease::view::release_json),
    })
}

/// The newest [`RECENT_LANDINGS`] landings of `newest`, newest first.
fn recent_landings(newest: &[&MergeEntry]) -> Vec<Value> {
    newest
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
        .collect()
}

/// The whole `queue_status` of the channel's queue `read`: [`queue_status`]
/// with each run under test live, and the newest `runs` runs with their
/// stats, at `now`.
pub(crate) fn channel_status(
    read: &crate::event_loop::factory::service::ChannelQueue,
    query: &QueueQuery,
    runs: usize,
    now: DateTime<Utc>,
) -> Value {
    let queue = QueueRead {
        target: &read.target,
        repo: &read.repo,
        page: &read.page,
        runner: read.runner.as_ref(),
    };
    let mut status = queue_status(&queue, query, now);
    status["testing"]["live"] =
        live::testing_live(&read.page, &read.live, read.runner_heard, now).into();
    status["recent_runs"] = runs::recent_runs(&read.runs, runs).into();
    status["run_stats"] = runs::run_stats(&read.runs);
    status
}

/// [`queue_status`] of `page`, merging into `main` in the repo folder
/// `repo`, with no cloud runner.
#[cfg(test)]
pub(crate) fn status_of(
    repo: &str,
    page: &QueuePage,
    query: &QueueQuery,
    now: DateTime<Utc>,
) -> Value {
    let read = QueueRead {
        target: "main",
        repo,
        page,
        runner: None,
    };
    queue_status(&read, query, now)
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

/// The queue's own hold in `page` (not a broken target, which is
/// `broken`): its kind (`runner`, `forge_unavailable`, `lease_lost`,
/// `systemic`), why,
/// since when, when it tries again, and what the runner printed.
fn hold_json(page: &QueuePage) -> Option<Value> {
    let hold = page
        .hold
        .as_ref()
        .filter(|hold| hold.kind != HoldKind::TargetBroken)?;
    Some(json!({
        "kind": hold.kind.label(),
        "reason": hold.reason,
        "since": hold.since.to_rfc3339(),
        "retry_at": hold.retry_at.to_rfc3339(),
        "tip": hold.target_tip.as_deref().map(short),
        "excerpt": hold
            .excerpt
            .as_deref()
            .map(|text| text.chars().take(EXCERPT_CHARS).collect::<String>()),
    }))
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

#[cfg(test)]
mod hold_tests {
    use super::*;
    use aura_exec_merge_queue::Hold;

    fn page_holding(kind: HoldKind) -> QueuePage {
        let since = DateTime::parse_from_rfc3339("2026-12-04T21:00:00Z")
            .map(|at| at.with_timezone(&Utc))
            .unwrap_or_default();
        QueuePage {
            entries: Vec::new(),
            older: 0,
            held: None,
            hold: Some(Hold {
                reason: "the runner can't run build `x` (exit 127)".to_string(),
                kind,
                since,
                retry_at: since + chrono::Duration::minutes(10),
                target_tip: Some("abcdef1234567890".to_string()),
                tests: Vec::new(),
                excerpt: Some("y".repeat(1_000)),
                suspects: Vec::new(),
            }),
            paused: None,
            cleared: None,
            claims: None,
            lease_releases: Vec::new(),
        }
    }

    fn read(page: &QueuePage) -> QueueRead<'_> {
        QueueRead {
            target: "main",
            repo: "r",
            page,
            runner: None,
        }
    }

    #[test]
    fn queue_status_shows_a_runner_hold_with_its_kind_and_reason() {
        let page = page_holding(HoldKind::Runner);
        let status = queue_status(&read(&page), &QueueQuery::default(), Utc::now());
        let hold = &status["hold"];
        assert_eq!(hold["kind"], "runner");
        assert_eq!(hold["reason"], "the runner can't run build `x` (exit 127)");
        assert_eq!(hold["retry_at"], "2026-12-04T21:10:00+00:00");
        let excerpt = hold["excerpt"].as_str().unwrap_or_default();
        assert_eq!(excerpt.chars().count(), EXCERPT_CHARS, "cut");
        assert_eq!(status["held"], "the runner can't run build `x` (exit 127)");
        assert!(status["broken"].is_null());
    }

    #[test]
    fn a_broken_target_is_not_the_queues_own_hold() {
        let page = page_holding(HoldKind::TargetBroken);
        let status = queue_status(&read(&page), &QueueQuery::default(), Utc::now());
        assert!(status["hold"].is_null());
        assert!(!status["broken"].is_null());
    }

    #[test]
    fn queue_status_shows_the_newest_lease_release() {
        let mut page = page_holding(HoldKind::Runner);
        let status = queue_status(&read(&page), &QueueQuery::default(), Utc::now());
        assert!(status["lease_released"].is_null());
        for by in ["user", "COO2"] {
            page.lease_releases
                .push(aura_exec_merge_queue::LeaseRelease {
                    by: by.to_string(),
                    reason: "cut off by a restart".to_string(),
                    at: Utc::now(),
                    holder: "hub:a:b".to_string(),
                    epoch: 3,
                    renewed_at: Utc::now(),
                    expires_at: Utc::now(),
                });
        }
        let status = queue_status(&read(&page), &QueueQuery::default(), Utc::now());
        assert_eq!(status["lease_released"]["by"], "COO2");
        assert_eq!(status["lease_released"]["holder"], "hub:a:b");
    }
}
