//! What the merge queues write to the swarm journal
//! ([`crate::app_log::swarm`]): each queue opened, push queued, entry
//! finished or held and change made by hand, and for the heartbeat what
//! each queue holds now ([`queues_now`]).

use super::{RepoQueue, SERVICE};
use crate::app_log::swarm::{record, text};
use aura_core_types::AgentId;
use aura_exec_merge_queue::runner::ActAnswer;
use aura_exec_merge_queue::{Enqueued, Hold, MergeEntry, MergeStatus, QueueAction, QueueError};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::sync::Arc;

/// Which repo `repo_queue` lands: `owner/name` on GitHub, else its
/// `origin`'s key, else its folder.
fn repo_of(repo_queue: &RepoQueue) -> String {
    repo_queue.origin.as_deref().map_or_else(
        || repo_queue.queue.repo().top.display().to_string(),
        |origin| {
            origin
                .strip_prefix("github.com/")
                .unwrap_or(origin)
                .to_string()
        },
    )
}

/// Seconds from `from` to `to`, when both are known.
fn secs(from: Option<DateTime<Utc>>, to: Option<DateTime<Utc>>) -> Option<i64> {
    Some((to? - from?).num_seconds())
}

pub(super) fn opened(repo_queue: &RepoQueue) {
    let fields = json!({
        "repo": repo_of(repo_queue),
        "folder": repo_queue.queue.repo().top.display().to_string(),
        "target": repo_queue.target(),
        "runner": repo_queue.runner.is_some(),
    });
    record("queue_opened", fields);
}

pub(super) fn enqueued(repo_queue: &RepoQueue, agent: AgentId, branch: &str, how: &Enqueued) {
    let how_word = match how {
        Enqueued::Added(_) => "added",
        Enqueued::Updated(_) => "updated",
        Enqueued::Duplicate(_) => "duplicate",
    };
    let fields = json!({
        "repo": repo_of(repo_queue),
        "id": how.id().to_string(),
        "branch": branch,
        "agent": crate::event_loop::swarm_log::short(agent),
        "how": how_word,
    });
    record("queue_enqueued", fields);
}

pub(super) fn not_queued(agent: AgentId, why: &str) {
    let fields = json!({
        "agent": crate::event_loop::swarm_log::short(agent),
        "why": text(why),
    });
    record("queue_not_queued", fields);
}

pub(super) fn finished(repo_queue: &RepoQueue, entry: &MergeEntry) {
    let mut fields = entry_fields(repo_queue, entry);
    fields["attempts"] = json!(entry.attempts);
    fields["detail"] = json!(entry.detail.as_deref().map(text));
    fields["waited_s"] = json!(secs(Some(entry.enqueued_at), entry.started_at));
    fields["ran_s"] = json!(secs(entry.started_at, entry.finished_at));
    record("queue_finished", fields);
}

pub(super) fn held(repo_queue: &RepoQueue, entry: &MergeEntry, hold: &Hold) {
    let mut fields = entry_fields(repo_queue, entry);
    fields["kind"] = json!(hold.kind);
    fields["why"] = json!(text(&hold.reason));
    fields["retry_at"] = json!(hold.retry_at);
    record("queue_held", fields);
}

fn entry_fields(repo_queue: &RepoQueue, entry: &MergeEntry) -> Value {
    json!({
        "repo": repo_of(repo_queue),
        "id": entry.id.to_string(),
        "branch": entry.branch,
        "status": entry.status,
        "agent": entry.origin.agent_name,
    })
}

/// `by` asked for `action` on `repo_queue`, which `done` answered.
pub(super) fn acted(
    repo_queue: &RepoQueue,
    action: &QueueAction,
    by: &str,
    done: &Result<ActAnswer, QueueError>,
) {
    let outcome = match done {
        Ok(Ok(_)) => "done".to_string(),
        Ok(Err(refused)) => format!("refused: {}", refused.0),
        Err(error) => format!("failed: {error}"),
    };
    let fields = json!({
        "repo": repo_of(repo_queue),
        "by": by,
        "action": action,
        "outcome": text(&outcome),
    });
    record("queue_action", fields);
}

/// `by` asked to release `repo_queue`'s landing lease for `reason`,
/// which `done` answered.
pub(super) fn lease_released(
    repo_queue: &RepoQueue,
    by: &str,
    reason: &str,
    done: &Result<aura_exec_merge_queue::LeaseRelease, aura_exec_merge_queue::Refused>,
) {
    let mut fields = json!({
        "repo": repo_of(repo_queue),
        "by": by,
        "reason": text(reason),
    });
    match done {
        Ok(release) => {
            fields["outcome"] = json!("released");
            fields["holder"] = json!(release.holder);
            fields["epoch"] = json!(release.epoch);
            fields["renewed_at"] = json!(release.renewed_at);
        }
        Err(refused) => fields["outcome"] = json!(text(&format!("refused: {}", refused.0))),
    }
    record("queue_lease_released", fields);
}

/// What each open queue holds now: how many wait and since when, what
/// runs, what finished last and what its runner says.
pub(crate) async fn queues_now() -> Vec<Value> {
    let Some(service) = SERVICE.get() else {
        return Vec::new();
    };
    let queues: Vec<Arc<RepoQueue>> = service.queues.lock().await.values().cloned().collect();
    let mut out = Vec::with_capacity(queues.len());
    for repo_queue in queues {
        out.push(queue_now(&repo_queue).await);
    }
    out
}

async fn queue_now(repo_queue: &RepoQueue) -> Value {
    let entries = repo_queue.queue.entries().await;
    let now = Some(Utc::now());
    let waiting: Vec<&MergeEntry> = entries
        .iter()
        .filter(|entry| entry.status == MergeStatus::Queued)
        .collect();
    let oldest = waiting.iter().map(|entry| entry.enqueued_at).min();
    let running: Vec<Value> = entries
        .iter()
        .filter(|entry| entry.status == MergeStatus::Running)
        .map(|entry| {
            json!({
                "id": entry.id.to_string(),
                "branch": entry.branch,
                "agent": entry.origin.agent_name,
                "running_s": secs(entry.started_at, now),
            })
        })
        .collect();
    let last = entries
        .iter()
        .filter(|entry| entry.finished_at.is_some())
        .max_by_key(|entry| entry.finished_at)
        .map(|entry| {
            json!({
                "id": entry.id.to_string(),
                "status": entry.status,
                "ago_s": secs(entry.finished_at, now),
            })
        });
    json!({
        "repo": repo_of(repo_queue),
        "queued": waiting.len(),
        "oldest_queued_s": secs(oldest, now),
        "running": running,
        "last_finished": last,
        "runner": repo_queue.runner.as_ref().map(|runner| text(&runner.line())),
    })
}
