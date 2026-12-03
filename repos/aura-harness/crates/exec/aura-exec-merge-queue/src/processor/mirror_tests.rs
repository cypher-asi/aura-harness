//! What the queue shows of the entries the runner it mirrors runs: they
//! show running in [`MergeQueue::page`] with their step, never in the
//! file, and go once the runner is forgotten or polled no more.

use super::page::{with_mirrored_runs, MirroredRuns, MIRROR_FRESH};
use super::tests::{open, request, Hangs};
use super::{MergeQueue, QueueEvent};
use crate::entry::{MergeEntry, MergeStatus};
use crate::progress::{Stage, StageMark};
use chrono::Utc;
use std::sync::Arc;

/// The runner's copy of `queue`'s entries, the first running on `stage`.
async fn runner_running(queue: &MergeQueue, stage: Stage) -> Vec<MergeEntry> {
    let mut entries = queue.entries().await;
    let started = Utc::now() - chrono::Duration::minutes(3);
    entries[0].status = MergeStatus::Running;
    entries[0].started_at = Some(started);
    entries[0].attempts = 1;
    entries[0].stage = Some(StageMark {
        stage,
        since: started,
    });
    entries
}

fn changes(events: &mut tokio::sync::broadcast::Receiver<QueueEvent>) -> usize {
    std::iter::from_fn(|| events.try_recv().ok())
        .filter(|event| *event == QueueEvent::Changed)
        .count()
}

#[tokio::test]
async fn the_runners_running_entry_shows_running_with_its_step_and_the_file_keeps_it_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let queue = open(dir.path(), Arc::new(Hangs)).await;
    queue.enqueue(request("aura/a")).await.unwrap();
    queue.enqueue(request("aura/b")).await.unwrap();
    let mut events = queue.subscribe();

    queue
        .mirror(runner_running(&queue, Stage::Building).await, None)
        .await
        .unwrap();

    let page = queue.page(10).await;
    assert_eq!(page.entries[0].status, MergeStatus::Running);
    assert_eq!(page.entries[0].id.as_str(), "q1", "under its own id");
    assert_eq!(
        page.entries[0].stage.map(|mark| mark.stage),
        Some(Stage::Building)
    );
    assert_eq!(page.entries[1].status, MergeStatus::Queued);
    let file = queue.entries().await;
    assert_eq!(file[0].status, MergeStatus::Queued, "never saved running");
    assert_eq!(file[0].stage, None);
    assert_eq!(changes(&mut events), 1, "a new run is news");

    queue
        .mirror(runner_running(&queue, Stage::Building).await, None)
        .await
        .unwrap();
    assert_eq!(changes(&mut events), 0, "the same step is not");
    queue
        .mirror(runner_running(&queue, Stage::Testing).await, None)
        .await
        .unwrap();
    assert_eq!(changes(&mut events), 1, "a new step is");

    queue.forget_mirrored_runs();
    assert_eq!(changes(&mut events), 1);
    assert_eq!(queue.page(10).await.entries[0].status, MergeStatus::Queued);
}

#[tokio::test]
async fn a_mirror_polled_no_more_stops_showing_its_runs() {
    let dir = tempfile::tempdir().unwrap();
    let queue = open(dir.path(), Arc::new(Hangs)).await;
    queue.enqueue(request("aura/a")).await.unwrap();
    let runs = MirroredRuns {
        at: Some(Utc::now() - MIRROR_FRESH - chrono::Duration::seconds(1)),
        entries: runner_running(&queue, Stage::Testing).await,
    };
    let page = with_mirrored_runs(queue.page(10).await, &runs, Utc::now());
    assert_eq!(page.entries[0].status, MergeStatus::Queued);
    let fresh = MirroredRuns {
        at: Some(Utc::now()),
        ..runs
    };
    let page = with_mirrored_runs(queue.page(10).await, &fresh, Utc::now());
    assert_eq!(page.entries[0].status, MergeStatus::Running);
}
