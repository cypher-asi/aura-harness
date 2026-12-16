//! Early conflict warnings: a queued entry whose merge with the target
//! would conflict is found when it is queued and each time an entry
//! merges (the target moved), and its agent is told then, with the
//! files, instead of only when the queue reaches it
//! ([`aura_exec_merge_queue::conflict_probe`]). One that merges cleanly
//! with the target is dry-run against the entries ahead of it that
//! change a file it changes ([`ahead_of`]): the conflict it meets once
//! one of them lands, told while that one is still being checked.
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
use aura_exec_merge_queue::conflict_probe::{probe, probe_ahead, Conflict};
use aura_exec_merge_queue::overlap;
use aura_exec_merge_queue::{
    short_sha, MergeEntry, MergeQueue, MergeStatus, UnionFiles, GIT_TIMEOUT,
};
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use tracing::{debug, info};

/// Most files named in one warning.
const SHOWN_FILES: usize = 8;
/// Most entries ahead one entry is dry-run against, nearest first.
const MAX_AHEAD: usize = 4;

/// Probe every queued entry of `queue` and warn the agents of those that
/// would conflict, once each.
pub(super) async fn probe_queued(hub: &AgentHub, queue: &MergeQueue, target: &str) {
    let entries = queue.entries().await;
    for (at, entry) in entries.iter().enumerate() {
        if entry.status == MergeStatus::Queued {
            probe_one(hub, queue, target, entry, &entries[..at]).await;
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
    let entries = queue.entries().await;
    if let Some(at) = entries.iter().position(|e| &e.id == id) {
        probe_one(hub, queue, target, &entries[at], &entries[..at]).await;
    }
}

/// Probe `entry` against the target, then, when that merges cleanly,
/// against the entries `before` it that are still to land
/// ([`ahead_of`]); warn its agent of the first conflict found.
pub(super) async fn probe_one(
    hub: &AgentHub,
    queue: &MergeQueue,
    target: &str,
    entry: &MergeEntry,
    before: &[MergeEntry],
) {
    match probe(queue.repo(), target, entry, GIT_TIMEOUT).await {
        Ok(Some(found)) => return warn(hub, entry, &found, notice(entry, target, &found)),
        Ok(None) => {}
        Err(why) => {
            debug!(entry = %entry.id, %why, "Could not dry-run a queued entry's merge");
            return;
        }
    }
    for ahead in ahead_of(entry, before) {
        match probe_ahead(queue.repo(), ahead, entry, GIT_TIMEOUT).await {
            Ok(Some(found)) => {
                let notice = notice_ahead(entry, ahead, target, &found);
                return warn(hub, entry, &found, notice);
            }
            Ok(None) => {}
            Err(why) => {
                debug!(entry = %entry.id, ahead = %ahead.id, %why, "Could not dry-run a merge with an entry ahead");
            }
        }
    }
}

/// Send `notice` of `found` to `entry`'s agent, unless it was told before.
fn warn(hub: &AgentHub, entry: &MergeEntry, found: &Conflict, notice: Option<Notice>) {
    if !told().first_time(entry, found) {
        return;
    }
    info!(entry = %entry.id, files = found.files.len(), "A queued entry would conflict");
    if let Some(notice) = notice {
        if hub.notices.send(notice).is_err() {
            tracing::warn!("The loop is gone; a conflict warning was not delivered");
        }
    }
}

/// Of the entries `before` `entry`, those to land first that change a
/// file it changes too, nearest first, at most [`MAX_AHEAD`]: the ones
/// worth a dry run.
fn ahead_of<'a>(entry: &MergeEntry, before: &'a [MergeEntry]) -> Vec<&'a MergeEntry> {
    let union = UnionFiles::none();
    let mine: HashSet<&str> = entry
        .files
        .iter()
        .map(String::as_str)
        .filter(|path| overlap::counts(path, &union))
        .collect();
    before
        .iter()
        .rev()
        .filter(|ahead| matches!(ahead.status, MergeStatus::Queued | MergeStatus::Running))
        .filter(|ahead| ahead.branch != entry.branch)
        .filter(|ahead| ahead.files.iter().any(|path| mine.contains(path.as_str())))
        .take(MAX_AHEAD)
        .collect()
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

/// The warning for `entry`'s agent that it would conflict with `ahead`,
/// queued before it, once that lands; `None` without an agent.
fn notice_ahead(
    entry: &MergeEntry,
    ahead: &MergeEntry,
    target: &str,
    found: &Conflict,
) -> Option<Notice> {
    let to = AgentId::from_hex(entry.origin.agent.as_deref()?).ok()?;
    let files = file_list(&found.files);
    let remote = ahead.remote.as_deref().unwrap_or("origin");
    Some(Notice {
        to,
        shown: format!(
            "{} {} would conflict with {} {} ahead of it in {files}",
            entry.id, entry.branch, ahead.id, ahead.branch
        ),
        prompt: format!(
            "Heads-up from the merge queue: your queued push of `{branch}` ({id}, {head}) \
             would conflict in {files} with `{ahead_branch}` ({ahead_id}), queued ahead of \
             it. Nothing is blocked, but if {ahead_id} lands first, your merge will fail when \
             its turn comes. See what it changes there now (`git fetch {remote} \
             {ahead_branch}` and `git diff {target}...FETCH_HEAD`); once it lands, pull \
             `{target}` into your branch, resolve those files, make the build and tests pass, \
             and ship again. Don't merge its branch into yours before it lands.",
            branch = entry.branch,
            id = entry.id,
            head = entry.short_head(),
            ahead_branch = ahead.branch,
            ahead_id = ahead.id,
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
            commits: aura_exec_merge_queue::CommitLog::default(),
            commit_node: None,
            pr: None,
            failure: None,
            parked_at: None,
            superseded_by: None,
            tested_by: None,
            stages: Vec::new(),
            place: None,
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

    fn queued(seq: u64, branch: &str, status: MergeStatus, files: &[&str]) -> MergeEntry {
        MergeEntry {
            id: EntryId::from_seq(seq),
            branch: branch.to_string(),
            status,
            files: files.iter().map(|file| (*file).to_string()).collect(),
            ..entry("h")
        }
    }

    #[test]
    fn only_entries_to_land_first_that_share_a_file_are_dry_run_nearest_first() {
        let lib = "crates/ui/src/lib.rs";
        let mine = queued(9, "aura/mine", MergeStatus::Queued, &[lib, "CHANGELOG.md"]);
        let before = [
            queued(1, "aura/far", MergeStatus::Queued, &[lib]),
            queued(2, "aura/landed", MergeStatus::Merged, &[lib]),
            queued(3, "aura/apart", MergeStatus::Queued, &["other.rs"]),
            queued(4, "aura/log", MergeStatus::Queued, &["CHANGELOG.md"]),
            queued(5, "aura/mine", MergeStatus::Queued, &[lib]),
            queued(6, "aura/near", MergeStatus::Running, &[lib]),
        ];
        let picked: Vec<&str> = ahead_of(&mine, &before)
            .iter()
            .map(|ahead| ahead.branch.as_str())
            .collect();
        assert_eq!(picked, ["aura/near", "aura/far"]);
    }

    #[test]
    fn the_agent_is_told_which_entry_ahead_it_would_conflict_with() {
        let mine = entry("6f37a6b8aa");
        let ahead = queued(171, "aura/swarm-view-rus471", MergeStatus::Running, &[]);
        let notice = notice_ahead(&mine, &ahead, "main", &conflict("abc")).unwrap();
        assert!(
            notice.shown.contains("q171 aura/swarm-view-rus471"),
            "{}",
            notice.shown
        );
        assert!(notice.prompt.contains("queued ahead"), "{}", notice.prompt);
        assert!(
            notice.prompt.contains("ui_events/places.rs"),
            "{}",
            notice.prompt
        );
        assert_eq!(
            notice.topic.as_deref(),
            Some("merge-queue:aura/channel-history-tab-rus201")
        );
    }

    #[test]
    fn long_file_lists_are_cut() {
        let files: Vec<String> = (0..10).map(|n| format!("f{n}")).collect();
        assert!(file_list(&files).ends_with("and 2 more"));
        assert_eq!(file_list(&files[..1]), "`f0`");
    }
}
