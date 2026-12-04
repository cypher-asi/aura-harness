//! The merge runner's panel, followed: while a channel's panel is open,
//! each run of its repo's queue that it shows (those running and the
//! newest finished ones, and a merge shown in full) gets its whole log
//! sent as it grows
//! ([`ChannelCommand::MergeRunnerOutput`]). A run on this computer is
//! read from the queue's own run logs; one on the cloud runner from the
//! runner (`POST /v1/queue/log`).
//!
//! ## Invariants
//!
//! - One watch per channel: opening the panel again replaces it, and
//!   closing it, the UI going or the service quitting ends it.
//! - A log larger than [`aura_exec_merge_queue::live::READ_MAX`] starts
//!   at its last whole lines under that size; the panel says the full
//!   log has more.
//! - A finished run is read to its end once, then left alone.
//! - A watch's first part of each run is marked `restart`: it is the
//!   log from its start (or its last `READ_MAX` bytes) again, so the UI
//!   replaces what it held instead of adding it a second time.

use super::coordinators::repo_queue_of;
use super::{RepoQueue, SERVICE};
use crate::event_loop::subagents::lock;
use aura_exec_merge_queue::live::READ_MAX;
use aura_exec_merge_queue::{LogChunk, LogQuery, MergeEntry, MergeStatus};
use aura_ui::events::{ChannelCommand, RunOutput};
use aura_ui::UiCommand;
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// How often an open panel's runs are read again.
const EVERY: Duration = Duration::from_secs(1);
/// Finished runs the panel shows the output of, newest first.
const FINISHED_SHOWN: usize = 3;

/// Each open panel's watch, by channel.
static WATCHES: LazyLock<Mutex<HashMap<String, CancellationToken>>> = LazyLock::new(Mutex::default);

/// What the UI asked of a channel's runs.
pub(crate) struct Watch {
    /// Whether a view shows them
    pub on: bool,
    /// The merge shown in full, whose run is sent too
    pub entry: Option<String>,
}

/// Channel `channel_id`'s merge runner panel, or a merge of its queue
/// shown in full, opened or closed (`watch`).
pub(crate) fn watch_runner(commands: &mpsc::Sender<UiCommand>, channel_id: String, watch: Watch) {
    let mut watches = lock(&WATCHES);
    if let Some(old) = watches.remove(&channel_id) {
        old.cancel();
    }
    let Some(service) = SERVICE.get() else {
        return;
    };
    if !watch.on {
        return;
    }
    let stop = service.quit.child_token();
    watches.insert(channel_id.clone(), stop.clone());
    tokio::spawn(follow(commands.clone(), (channel_id, watch.entry), stop));
}

/// A run, by entry and attempt.
type RunKey = (String, u32);

/// Send `channel_id`'s runs' output to the UI until `stop`, `entry`'s
/// among them.
async fn follow(
    commands: mpsc::Sender<UiCommand>,
    (channel_id, entry): (String, Option<String>),
    stop: CancellationToken,
) {
    let mut next: HashMap<RunKey, u64> = HashMap::new();
    let mut done: HashSet<RunKey> = HashSet::new();
    loop {
        if let Some((_, repo_queue)) = repo_queue_of(&channel_id).await {
            let entries = repo_queue.queue.entries().await;
            for entry in shown_runs(&entries, entry.as_deref()) {
                let key = (entry.id.to_string(), entry.attempts.max(1));
                if done.contains(&key) {
                    continue;
                }
                let from = next.get(&key).copied();
                let Some((output, read_to, ended)) = read(&repo_queue, entry, key.1, from).await
                else {
                    if entry.status != MergeStatus::Running {
                        done.insert(key);
                    }
                    continue;
                };
                next.insert(key.clone(), read_to);
                if entry.status != MergeStatus::Running && ended {
                    done.insert(key.clone());
                }
                if output.text.is_empty() && from.is_some() {
                    continue;
                }
                let command = UiCommand::Channel(ChannelCommand::MergeRunnerOutput {
                    channel_id: channel_id.clone(),
                    entry_id: key.0,
                    output,
                });
                if commands.send(command).await.is_err() {
                    return;
                }
            }
        }
        tokio::select! {
            () = stop.cancelled() => return,
            () = tokio::time::sleep(EVERY) => {}
        }
    }
}

/// The runs the panel shows output for: every running one, the newest
/// finished ones that ran, and `shown` (an entry's id) when it ran.
fn shown_runs<'a>(entries: &'a [MergeEntry], shown: Option<&str>) -> Vec<&'a MergeEntry> {
    let mut finished: Vec<&MergeEntry> = entries
        .iter()
        .filter(|entry| entry.status.is_finished() && entry.started_at.is_some())
        .collect();
    finished.sort_by_key(|entry| std::cmp::Reverse(entry.finished_at));
    finished.truncate(FINISHED_SHOWN);
    let running = entries
        .iter()
        .filter(|entry| entry.status == MergeStatus::Running);
    let mut runs: Vec<&MergeEntry> = finished.into_iter().chain(running).collect();
    let full = entries
        .iter()
        .find(|entry| Some(entry.id.as_str()) == shown && entry.started_at.is_some());
    if let Some(full) = full.filter(|full| !runs.iter().any(|run| run.id == full.id)) {
        runs.push(full);
    }
    runs
}

/// What of `entry`'s attempt `attempt` follows byte `from` (from its
/// last [`READ_MAX`] bytes the first time), where the next read starts,
/// and whether it reached the end. `None` when it has no log here or on
/// the runner.
async fn read(
    repo_queue: &RepoQueue,
    entry: &MergeEntry,
    attempt: u32,
    from: Option<u64>,
) -> Option<(RunOutput, u64, bool)> {
    let query = |from| LogQuery {
        id: entry.id.clone(),
        entry: Some((entry.branch.clone(), entry.head.clone())),
        attempt: Some(attempt),
        from,
    };
    let mut chunk = read_at(repo_queue, &query(from.unwrap_or(0))).await?;
    let mut skipped = 0;
    if from.is_none() && chunk.len > chunk.next {
        skipped = chunk.len.saturating_sub(READ_MAX);
        chunk = read_at(repo_queue, &query(skipped)).await?;
        // The cut starts mid-line: the panel starts at the next whole one.
        if let Some(end) = chunk.text.find('\n') {
            chunk.text.drain(..=end);
        }
    }
    let ended = chunk.next >= chunk.len;
    // A watch's first part is read from the log's start (or its last
    // READ_MAX bytes) again, so it replaces what the panel held.
    let output = RunOutput {
        attempt,
        text: chunk.text,
        skipped,
        path: Some(chunk.path),
        restart: from.is_none(),
    };
    Some((output, chunk.next, ended))
}

/// `query` of the queue's own logs, else of its runner's newest attempt
/// of the entry: the runner counts attempts of its own.
async fn read_at(repo_queue: &RepoQueue, query: &LogQuery) -> Option<LogChunk> {
    if let Some(chunk) = repo_queue.queue.run_logs().read(query).await {
        return Some(chunk);
    }
    let newest = LogQuery {
        attempt: None,
        ..query.clone()
    };
    repo_queue.runner.as_ref()?.log(&newest).await
}
