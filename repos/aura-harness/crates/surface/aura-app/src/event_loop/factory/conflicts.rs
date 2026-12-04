//! Early conflict warnings: a queued entry whose merge with the target
//! would conflict is found when it is queued and each time an entry
//! merges (the target moved), and its agent is told then, with the
//! files, instead of only when the queue reaches it
//! ([`aura_exec_merge_queue::conflict_probe`]).
//!
//! ## Invariants
//!
//! - A warning, never a verdict: the entry stays queued and its real
//!   merge decides. Nothing is blocked or failed here.
//! - An entry is told once per head, target tip and file set ([`Told`]):
//!   a re-probe that finds the same conflict stays quiet.
//! - Only `Queued` entries are probed; the running one is being merged.
//! - A warning is urgent and on its branch's topic ([`entry_topic`]): one
//!   for a newer target tip takes the waiting one's place, and the
//!   branch's next push or landing drops it, so an agent acts on one.

use crate::event_loop::notices::Notice;
use crate::event_loop::subagents::AgentHub;
use aura_core_types::AgentId;
use aura_exec_merge_queue::conflict_probe::{probe, Conflict};
use aura_exec_merge_queue::{short_sha, MergeEntry, MergeQueue, MergeStatus, GIT_TIMEOUT};
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use tracing::{debug, info};

/// Most files named in one warning.
const SHOWN_FILES: usize = 8;

/// Probe every queued entry of `queue` and warn the agents of those that
/// would conflict, once each.
pub(super) async fn probe_queued(hub: &AgentHub, queue: &MergeQueue, target: &str) {
    for entry in queue.entries().await {
        if entry.status == MergeStatus::Queued {
            probe_one(hub, queue, target, &entry).await;
        }
    }
}

/// Re-probe `queue`'s queued entries off this task: the target moved.
pub(super) fn spawn_probe(hub: std::sync::Arc<AgentHub>, queue: MergeQueue, target: String) {
    tokio::spawn(async move { probe_queued(&hub, &queue, &target).await });
}

/// Probe entry `id` of `queue`, just queued.
pub(super) async fn probe_entry(
    hub: &AgentHub,
    queue: &MergeQueue,
    target: &str,
    id: &aura_exec_merge_queue::EntryId,
) {
    let entry = queue.entries().await.into_iter().find(|e| &e.id == id);
    if let Some(entry) = entry {
        probe_one(hub, queue, target, &entry).await;
    }
}

/// Probe `entry` and warn its agent when it would conflict.
pub(super) async fn probe_one(
    hub: &AgentHub,
    queue: &MergeQueue,
    target: &str,
    entry: &MergeEntry,
) {
    let found = match probe(queue.repo(), target, entry, GIT_TIMEOUT).await {
        Ok(Some(found)) => found,
        Ok(None) => return,
        Err(why) => {
            debug!(entry = %entry.id, %why, "Could not dry-run a queued entry's merge");
            return;
        }
    };
    if !told().first_time(entry, &found) {
        return;
    }
    info!(entry = %entry.id, files = found.files.len(), "A queued entry would conflict");
    if let Some(notice) = notice(entry, target, &found) {
        if hub.notices.send(notice).is_err() {
            tracing::warn!("The loop is gone; a conflict warning was not delivered");
        }
    }
}

/// The warning for `entry`'s agent, when it has one.
fn notice(entry: &MergeEntry, target: &str, found: &Conflict) -> Option<Notice> {
    let to = AgentId::from_hex(entry.origin.agent.as_deref()?).ok()?;
    let files = file_list(&found.files);
    let tip = short_sha(&found.target_tip);
    Some(Notice {
        to,
        shown: format!(
            "{} {} would conflict with {target} at {tip} in {files}",
            entry.id, entry.branch
        ),
        prompt: format!(
            "Heads-up from the merge queue: your queued push of `{branch}` ({id}, {head}) \
             would conflict with `{target}` at {tip} in {files}, because `{target}` moved \
             since you pushed. It is still queued and nothing is blocked, but when its turn \
             comes the merge will fail unless you fix it first: pull `{target}` into your \
             branch, resolve those files, make the build and tests pass, and ship again. \
             The new push takes this entry's place in the queue.",
            branch = entry.branch,
            id = entry.id,
            head = entry.short_head(),
        ),
        inbox: None,
        topic: Some(entry_topic(&entry.branch)),
        urgent: true,
    })
}

/// The topic of the merge queue's notices about `branch`'s entry, its
/// conflict warning and its failure ([`Notice::topic`]).
pub(super) fn entry_topic(branch: &str) -> String {
    format!("merge-queue:{branch}")
}

/// `files`, the first [`SHOWN_FILES`], backticked.
fn file_list(files: &[String]) -> String {
    let shown: Vec<String> = files
        .iter()
        .take(SHOWN_FILES)
        .map(|file| format!("`{file}`"))
        .collect();
    let more = files.len().saturating_sub(SHOWN_FILES);
    if more == 0 {
        shown.join(", ")
    } else {
        format!("{} and {more} more", shown.join(", "))
    }
}

/// The warnings given in this process.
#[derive(Default)]
struct Told(Mutex<HashSet<String>>);

impl Told {
    /// Whether `entry` wasn't told of `found` before; remembers it.
    fn first_time(&self, entry: &MergeEntry, found: &Conflict) -> bool {
        let key = format!(
            "{}|{}|{}|{}",
            entry.id,
            entry.head,
            found.target_tip,
            found.files.join("\0")
        );
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(key)
    }
}

fn told() -> &'static Told {
    static TOLD: OnceLock<Told> = OnceLock::new();
    TOLD.get_or_init(Told::default)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_exec_merge_queue::{EntryId, Origin};

    fn entry(head: &str) -> MergeEntry {
        MergeEntry {
            id: EntryId::from_seq(172),
            branch: "aura/channel-history-tab-rus201".to_string(),
            head: head.to_string(),
            remote: Some("origin".to_string()),
            origin: Origin {
                agent: Some(AgentId::new([3; 32]).to_hex()),
                agent_name: Some("RUS201".to_string()),
                ..Origin::default()
            },
            status: MergeStatus::Queued,
            enqueued_at: chrono::Utc::now(),
            pushed_at: None,
            started_at: None,
            finished_at: None,
            updated_at: None,
            attempts: 0,
            detail: None,
            merged: None,
            files: Vec::new(),
            pr: None,
            failure: None,
            parked_at: None,
            superseded_by: None,
            tested_by: None,
            stages: Vec::new(),
            lane: None,
        }
    }

    fn conflict(tip: &str) -> Conflict {
        Conflict {
            target_tip: tip.to_string(),
            files: vec!["crates/surface/aura-app/src/event_loop/ui_events/places.rs".to_string()],
        }
    }

    #[test]
    fn the_agent_is_told_the_files_and_how_to_fix_it() {
        let notice = notice(&entry("6f37a6b8aa"), "main", &conflict("3f1cb0ebbb")).unwrap();
        assert_eq!(notice.to, AgentId::new([3; 32]));
        assert!(notice.shown.contains("q172"), "{}", notice.shown);
        assert!(
            notice.prompt.contains("ui_events/places.rs"),
            "{}",
            notice.prompt
        );
        assert!(notice.prompt.contains("3f1cb0eb"), "{}", notice.prompt);
        assert!(notice.prompt.contains("still queued"), "{}", notice.prompt);
        assert!(notice.urgent);
        assert_eq!(
            notice.topic.as_deref(),
            Some("merge-queue:aura/channel-history-tab-rus201")
        );
        let mut stranger = entry("h");
        stranger.origin.agent = None;
        assert!(super::notice(&stranger, "main", &conflict("t")).is_none());
    }

    #[test]
    fn an_entry_is_told_once_per_head_tip_and_files() {
        let told = Told::default();
        assert!(told.first_time(&entry("h1"), &conflict("t1")));
        assert!(
            !told.first_time(&entry("h1"), &conflict("t1")),
            "same again"
        );
        assert!(
            told.first_time(&entry("h1"), &conflict("t2")),
            "the target moved"
        );
        assert!(told.first_time(&entry("h2"), &conflict("t2")), "a new push");
    }

    #[test]
    fn long_file_lists_are_cut() {
        let files: Vec<String> = (0..10).map(|n| format!("f{n}")).collect();
        assert!(file_list(&files).ends_with("and 2 more"));
        assert_eq!(file_list(&files[..1]), "`f0`");
    }
}
