//! The hook on a merge queue's events, and the worker that backfills the
//! target's history, catches up with landings it missed and retries
//! fallbacks.

use crate::feed::ReleaseFeed;
use crate::git;
use crate::landing::Landing;
use aura_core_types::time::now_ms;
use aura_exec_merge_queue::QueueEvent;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast::{self, error::RecvError};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info};

/// Field and record separators of the history's `git log` format.
const FIELD: char = '\u{1f}';
const RECORD: char = '\u{1e}';

/// How the worker paces itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerPace {
    /// Commits of the target's history the first pass backfills
    pub backfill: usize,
    /// Commits each later pass looks through for landings it missed
    pub catch_up: usize,
    /// Time between passes
    pub every: Duration,
}

impl Default for WorkerPace {
    fn default() -> Self {
        Self {
            backfill: 2_000,
            catch_up: 50,
            every: Duration::from_secs(120),
        }
    }
}

/// Record every landing `events` announce in `feed`, each in a task of
/// its own so the queue's other listeners never wait on a model, until
/// `quit` or the queue goes. A lag (events dropped) is caught up from
/// the target's history.
pub async fn follow(
    mut events: broadcast::Receiver<QueueEvent>,
    feed: Arc<ReleaseFeed>,
    quit: CancellationToken,
) {
    loop {
        let event = tokio::select! {
            () = quit.cancelled() => return,
            event = events.recv() => event,
        };
        match event {
            Ok(QueueEvent::Finished(entry)) => {
                let Some(landing) = Landing::from_entry(&entry) else {
                    continue;
                };
                let feed = Arc::clone(&feed);
                tokio::spawn(async move { feed.record_landing(&landing).await });
            }
            Ok(QueueEvent::Changed | QueueEvent::Held { .. }) => {}
            Err(RecvError::Lagged(missed)) => {
                debug!(missed, "The release feed missed queue events; catching up");
                let feed = Arc::clone(&feed);
                tokio::spawn(async move { catch_up(&feed, WorkerPace::default().catch_up).await });
            }
            Err(RecvError::Closed) => return,
        }
    }
}

/// Backfill `feed` with up to `pace.backfill` commits of the target's
/// history, then every `pace.every` catch up with the newest
/// `pace.catch_up` and ask again about the fallbacks due, until `quit`.
pub async fn worker(feed: Arc<ReleaseFeed>, pace: WorkerPace, quit: CancellationToken) {
    let backfilled = catch_up(&feed, pace.backfill).await;
    info!(backfilled, repo = %feed.repo.name, "Release feed backfilled");
    loop {
        feed.retry_due(now_ms()).await;
        tokio::select! {
            () = quit.cancelled() => return,
            () = tokio::time::sleep(pace.every) => {}
        }
        catch_up(&feed, pace.catch_up).await;
    }
}

/// Store a fallback, due now, for each landing among the newest `limit`
/// commits of the target's first-parent history that has no record.
/// Returns how many were stored.
pub async fn catch_up(feed: &ReleaseFeed, limit: usize) -> usize {
    feed.fetch_target().await;
    let landings = history(feed, limit).await;
    feed.insert_fallbacks(&landings).await
}

/// The landings among the newest `limit` commits of the target's
/// first-parent history, newest first: the feed's fetched copy of the
/// target, else `origin`'s, else the local branch.
pub async fn history(feed: &ReleaseFeed, limit: usize) -> Vec<Landing> {
    let target = &feed.repo.target;
    let top = &feed.repo.top;
    let refs = [
        format!("refs/aura-release-feed/{target}"),
        format!("refs/remotes/origin/{target}"),
        format!("refs/heads/{target}"),
    ];
    let max = format!("--max-count={limit}");
    let format = format!("--format=%H{FIELD}%ct{FIELD}%s{FIELD}%b{RECORD}");
    for reference in &refs {
        let args = ["log", "--first-parent", &max, &format, reference.as_str()];
        if let Ok(log) = git::run(top, &args, feed.limits.git).await {
            return parse_history(&log);
        }
    }
    debug!(%target, "No history of the target to backfill from");
    Vec::new()
}

/// The landings in `git log` output of the history's format.
fn parse_history(log: &str) -> Vec<Landing> {
    log.split(RECORD)
        .filter_map(|record| {
            let mut fields = record.trim_start_matches('\n').splitn(4, FIELD);
            let commit = fields.next()?.trim();
            let seconds: u64 = fields.next()?.trim().parse().ok()?;
            let subject = fields.next()?;
            let body = fields.next().unwrap_or_default();
            Landing::from_history(commit, seconds.saturating_mul(1000), subject, body)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::parse_history;

    #[test]
    fn history_records_become_landings_and_sync_merges_are_left_out() {
        let log = "aaaa\u{1f}10\u{1f}Merge aura/x-rus1 (q2) through the merge queue\u{1f}\nAura-Queue-Entry: q2 aura/x-rus1 bbbb\n\u{1e}\ncccc\u{1f}5\u{1f}Merge branch 'main' into y\u{1f}\u{1e}\ndddd\u{1f}3\u{1f}fix: a bug\u{1f}\u{1e}\n";
        let landings = parse_history(log);
        let commits: Vec<&str> = landings.iter().map(|l| l.commit.as_str()).collect();
        assert_eq!(commits, ["aaaa", "dddd"]);
        assert_eq!(landings[0].landed_ms, 10_000);
        assert_eq!(landings[0].entry.as_deref(), Some("q2"));
    }
}
