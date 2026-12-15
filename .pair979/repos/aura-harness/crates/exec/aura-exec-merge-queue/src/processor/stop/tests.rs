//! A planned stop leaves an entry's attempts untouched; a crash still
//! counts; git work under way at the stop finishes.

use super::super::tests::{open, request, Hangs, Recorder};
use super::*;
use crate::entry::{MergeEntry, MergeStatus};
use crate::integrate::Integrator;
use crate::live::Feed;
use crate::state::RunOutcome;
use async_trait::async_trait;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Wait until `ready` holds for `queue`; panics after ten seconds.
async fn until(queue: &MergeQueue, ready: impl Fn(&MergeQueue, &[MergeEntry]) -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        if ready(queue, &queue.entries().await) {
            return;
        }
        assert!(tokio::time::Instant::now() < deadline, "never got there");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn running(_: &MergeQueue, entries: &[MergeEntry]) -> bool {
    entries
        .first()
        .is_some_and(|e| e.status == MergeStatus::Running)
}

/// Run `queue`'s processor until `ready`, then stop it as a restart does.
async fn run_then_stop(queue: &MergeQueue, ready: fn(&MergeQueue, &[MergeEntry]) -> bool) {
    run_then_cancel(queue, ready, CancellationToken::new()).await;
}

/// [`run_then_stop`] with `cancel` as the stop: an integrator waiting on
/// it goes on exactly when the stop comes.
async fn run_then_cancel(
    queue: &MergeQueue,
    ready: fn(&MergeQueue, &[MergeEntry]) -> bool,
    cancel: CancellationToken,
) {
    let task = tokio::spawn({
        let (queue, cancel) = (queue.clone(), cancel.clone());
        async move { queue.run(cancel).await }
    });
    until(queue, ready).await;
    cancel.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn three_planned_stops_mid_run_cost_no_attempt() {
    let dir = tempfile::tempdir().unwrap();
    for _ in 0..3 {
        // A new process each time, as after a restart.
        let queue = open(dir.path(), Arc::new(Hangs)).await;
        if queue.entries().await.is_empty() {
            queue.enqueue(request("a")).await.unwrap();
        }
        run_then_stop(&queue, running).await;
        let entry = &queue.entries().await[0];
        assert_eq!((entry.status, entry.attempts), (MergeStatus::Queued, 0));
    }
    let queue = open(dir.path(), Arc::new(Recorder::default())).await;
    let (processor, failed) = super::super::tests::processor(&queue).await;
    assert!(failed.is_empty());
    let landed = processor.process_next().await.unwrap().unwrap();
    assert_eq!((landed.status, landed.attempts), (MergeStatus::Merged, 1));
}

#[tokio::test]
async fn a_run_aborted_without_a_clean_stop_still_counts() {
    let dir = tempfile::tempdir().unwrap();
    let queue = open(dir.path(), Arc::new(Hangs)).await;
    queue.enqueue(request("a")).await.unwrap();
    let task = tokio::spawn({
        let queue = queue.clone();
        async move { queue.run(CancellationToken::new()).await }
    });
    until(&queue, running).await;
    task.abort();
    let _ = task.await;

    let queue = open(dir.path(), Arc::new(Hangs)).await;
    super::super::tests::processor(&queue).await;
    let entry = &queue.entries().await[0];
    assert_eq!((entry.status, entry.attempts), (MergeStatus::Queued, 1));
}

/// In its landing step until the queue is stopped, then merged.
struct SlowLanding {
    feed: Feed,
    stopped: CancellationToken,
}

#[async_trait]
impl Integrator for SlowLanding {
    async fn integrate(&self, entry: &MergeEntry) -> RunOutcome {
        self.feed.begin(std::slice::from_ref(entry));
        self.feed.stage(Stage::Land, "landing on main");
        self.stopped.cancelled().await;
        self.feed.end(true);
        RunOutcome::Merged {
            merged: format!("m-{}", entry.branch),
            note: "pushed".to_string(),
            pr: None,
        }
    }

    fn feed(&self) -> Option<Feed> {
        Some(self.feed.clone())
    }
}

fn landing(queue: &MergeQueue, _: &[MergeEntry]) -> bool {
    matches!(queue.feed().phase(), Some((Some(Stage::Land), _)))
}

#[tokio::test]
async fn a_landing_under_way_at_a_stop_finishes_and_is_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let stopped = CancellationToken::new();
    let integrator = Arc::new(SlowLanding {
        feed: Feed::new(),
        stopped: stopped.clone(),
    });
    let queue = open(dir.path(), integrator).await;
    queue.enqueue(request("a")).await.unwrap();
    run_then_cancel(&queue, landing, stopped).await;

    let entry = &queue.entries().await[0];
    assert_eq!((entry.status, entry.attempts), (MergeStatus::Merged, 1));
}

/// A step that ended its run in the feed but is still saving its end is
/// let finish: a stop right then neither drops a landing that reached
/// the target nor puts it back uncharged. Paused time makes the stop's
/// look at the feed come before the save ends.
#[tokio::test(start_paused = true)]
async fn a_run_still_being_recorded_at_a_stop_is_waited_for() {
    let dir = tempfile::tempdir().unwrap();
    let feed = Feed::new();
    let stopped = CancellationToken::new();
    let integrator = SlowLanding {
        feed: feed.clone(),
        stopped,
    };
    let queue = open(dir.path(), Arc::new(integrator)).await;
    queue.enqueue(request("a")).await.unwrap();
    let saving = LOOK * 5;

    // The stop comes in its landing; it ends and saves meanwhile.
    feed.begin(&queue.entries().await);
    feed.stage(Stage::Land, "landing on main");
    let step = std::pin::pin!(async {
        feed.end(true);
        let _recording = queue.recording();
        tokio::time::sleep(saving).await;
        "saved"
    });
    assert_eq!(queue.settle_for_stop(step).await, Some("saved"));

    // The stop comes after it ended, while it saves.
    let recording = queue.recording();
    let step = std::pin::pin!(async move {
        tokio::time::sleep(saving).await;
        drop(recording);
        "saved"
    });
    assert_eq!(queue.settle_for_stop(step).await, Some("saved"));

    // Nothing ended or saving: dropped at once.
    let step = std::pin::pin!(std::future::pending::<&str>());
    assert_eq!(queue.settle_for_stop(step).await, None);
}

/// Merges until the queue is stopped, then tests for good.
struct MergesThenTests {
    feed: Feed,
    stopped: CancellationToken,
    tested: std::sync::atomic::AtomicBool,
}

#[async_trait]
impl Integrator for MergesThenTests {
    async fn integrate(&self, entry: &MergeEntry) -> RunOutcome {
        self.feed.begin(std::slice::from_ref(entry));
        self.feed.stage(Stage::Merge, "merging");
        self.stopped.cancelled().await;
        self.feed.stage(Stage::Test, "testing");
        self.tested.store(true, std::sync::atomic::Ordering::SeqCst);
        std::future::pending().await
    }

    fn feed(&self) -> Option<Feed> {
        Some(self.feed.clone())
    }
}

fn merging(queue: &MergeQueue, _: &[MergeEntry]) -> bool {
    matches!(queue.feed().phase(), Some((Some(Stage::Merge), _)))
}

#[tokio::test]
async fn a_merge_under_way_at_a_stop_runs_on_until_its_checks_then_waits_uncharged() {
    let dir = tempfile::tempdir().unwrap();
    let stopped = CancellationToken::new();
    let integrator = Arc::new(MergesThenTests {
        feed: Feed::new(),
        stopped: stopped.clone(),
        tested: std::sync::atomic::AtomicBool::new(false),
    });
    let queue = open(dir.path(), integrator.clone()).await;
    queue.enqueue(request("a")).await.unwrap();
    run_then_cancel(&queue, merging, stopped).await;

    assert!(
        integrator.tested.load(std::sync::atomic::Ordering::SeqCst),
        "the merge finished before the run was cut off"
    );
    let entry = &queue.entries().await[0];
    assert_eq!((entry.status, entry.attempts), (MergeStatus::Queued, 0));
}

#[test]
fn only_git_work_outside_the_checks_runs_on_after_a_stop() {
    let at = |stage| Some((stage, Duration::ZERO));
    let cases = [
        (None, false),
        (at(None), true),
        (at(Some(Stage::Merge)), true),
        (at(Some(Stage::Build)), false),
        (at(Some(Stage::Test)), false),
        (at(Some(Stage::Land)), true),
    ];
    for (phase, runs_on) in cases {
        assert_eq!(in_git_work(phase), runs_on, "{phase:?}");
    }
}

/// Run `queue`'s processor until its entry runs, then stop it for
/// trouble, as the machine watchdog does.
async fn run_then_stop_for_trouble(queue: &MergeQueue) {
    let cancel = CancellationToken::new();
    let task = tokio::spawn({
        let (queue, cancel) = (queue.clone(), cancel.clone());
        async move { queue.run(cancel).await }
    });
    until(queue, running).await;
    queue.charge_next_stop("restarted by the machine watchdog");
    cancel.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn a_stop_for_trouble_costs_one_attempt_and_three_fail_the_entry() {
    let dir = tempfile::tempdir().unwrap();
    for attempts in 1..=3 {
        let queue = open(dir.path(), Arc::new(Hangs)).await;
        if queue.entries().await.is_empty() {
            queue.enqueue(request("a")).await.unwrap();
        }
        run_then_stop_for_trouble(&queue).await;
        let entry = &queue.entries().await[0];
        if attempts < 3 {
            assert_eq!(
                (entry.status, entry.attempts),
                (MergeStatus::Queued, attempts)
            );
            let detail = entry.detail.clone().unwrap_or_default();
            assert!(
                detail.starts_with("restarted by the machine watchdog"),
                "{detail}"
            );
        } else {
            assert_eq!(entry.status, MergeStatus::Failed, "{entry:?}");
        }
    }
}

#[tokio::test]
async fn a_planned_stop_after_a_stop_for_trouble_is_uncharged_again() {
    let dir = tempfile::tempdir().unwrap();
    let queue = open(dir.path(), Arc::new(Hangs)).await;
    queue.enqueue(request("a")).await.unwrap();
    run_then_stop_for_trouble(&queue).await;
    run_then_stop(&queue, running).await;

    let entry = &queue.entries().await[0];
    assert_eq!((entry.status, entry.attempts), (MergeStatus::Queued, 1));
}

#[tokio::test]
async fn a_stopped_run_is_recorded_as_interrupted_by_a_restart_or_the_runner() {
    use crate::runs::{RunCause, RunResult};
    let dir = tempfile::tempdir().unwrap();
    let queue = open(dir.path(), Arc::new(Hangs)).await;
    queue.enqueue(request("a")).await.unwrap();
    run_then_stop(&queue, running).await;
    run_then_stop_for_trouble(&queue).await;

    let runs = queue.recent_runs(10).await;
    let read: Vec<_> = runs.iter().map(|run| (run.outcome, run.cause)).collect();
    assert_eq!(
        read,
        [
            (RunResult::Interrupted, RunCause::Runner),
            (RunResult::Interrupted, RunCause::Restart),
        ]
    );
    assert_eq!(runs[1].entries[0].branch, "a");
    assert!(runs[0]
        .reason
        .starts_with("restarted by the machine watchdog"));
    assert_eq!((runs[1].seq, runs[0].seq), (1, 2));
}
