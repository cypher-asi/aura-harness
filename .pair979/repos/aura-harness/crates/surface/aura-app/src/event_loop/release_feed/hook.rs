//! Starting a repo's release feed beside its merge queue: the hook on
//! the queue's landings, and the worker that backfills, catches up and
//! retries (`aura_exec_release_feed`).

use super::classifier::KernelClassifier;
use crate::event_loop::subagents::AgentHub;
use aura_exec_merge_queue::MergeQueue;
use aura_exec_release_feed::feed::OnChange;
use aura_exec_release_feed::{follow, worker, FeedRepo, Limits, ReleaseFeed, WorkerPace};
use aura_store_db::release_feed::ReleaseRecord;
use aura_ui::events::ReleaseFeedUpdate;
use aura_ui::UiCommand;
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info};

/// Environment variable that turns the release feed off when `0`.
const SWITCH_ENV: &str = "AURA_RELEASE_FEED";

/// A repo queue's release feed, to start.
pub(crate) struct FeedJob {
    pub(crate) hub: Arc<AgentHub>,
    pub(crate) commands: mpsc::Sender<UiCommand>,
    pub(crate) queue: MergeQueue,
    /// The branch it lands on
    pub(crate) target: String,
    /// Its `origin`'s key, the records' repo name when known
    pub(crate) origin: Option<String>,
    pub(crate) quit: CancellationToken,
}

/// Start `job`'s feed: nothing without the database or with
/// `AURA_RELEASE_FEED=0`.
pub(crate) fn spawn(job: FeedJob) {
    // The app's tests script their model's replies and count the UI's
    // commands; a feed backfilling their repos would take both. The feed
    // itself is tested in `aura-exec-release-feed`.
    if cfg!(test) {
        return;
    }
    if std::env::var(SWITCH_ENV).is_ok_and(|value| value.trim() == "0") {
        debug!("The release feed is off");
        return;
    }
    let Some(store) = job.hub.release_feed.clone() else {
        return;
    };
    let limits = Limits::default();
    let top = job.queue.repo().top.clone();
    let repo = FeedRepo {
        name: job
            .origin
            .clone()
            .unwrap_or_else(|| top.display().to_string()),
        top,
        target: job.target,
    };
    info!(repo = %repo.name, target = %repo.target, "Starting the release feed");
    let classifier = Arc::new(KernelClassifier::new(Arc::clone(&job.hub), limits.model));
    let feed = Arc::new(ReleaseFeed::new(
        store,
        classifier,
        repo,
        on_change(job.commands),
        limits,
    ));
    tokio::spawn(follow(
        job.queue.subscribe(),
        Arc::clone(&feed),
        job.quit.clone(),
    ));
    tokio::spawn(backfill_then_work(job.queue, feed, job.quit));
}

/// Learn the PRs of past landings from the queue's history, which git's
/// doesn't name, then backfill, catch up and retry ([`worker`]).
async fn backfill_then_work(queue: MergeQueue, feed: Arc<ReleaseFeed>, quit: CancellationToken) {
    let pace = WorkerPace::default();
    let history = queue.page(pace.backfill).await;
    let learned = feed.learn(&history.entries);
    debug!(
        learned,
        "The release feed learned the queue's past landings"
    );
    worker(feed, pace, quit).await;
}

/// Tells the UI of each record stored or changed. A full channel drops
/// the note: an open page reads the record again when it next asks.
fn on_change(commands: mpsc::Sender<UiCommand>) -> OnChange {
    Arc::new(move |record: &ReleaseRecord| {
        let update = ReleaseFeedUpdate::Changed(Box::new(record.clone()));
        if commands.try_send(UiCommand::ReleaseFeed(update)).is_err() {
            debug!(commit = %record.merge_commit, "The UI missed a release feed change");
        }
    })
}
