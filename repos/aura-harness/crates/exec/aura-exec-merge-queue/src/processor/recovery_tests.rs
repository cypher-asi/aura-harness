//! An entry never stays running with nothing behind it: a processor that
//! panicked starts again, a run whose end was never saved runs again, and
//! a hub without the lease still puts back what it left running.

use super::tests::{open, processor, request, Recorder};
use super::*;
use crate::entry::MergeStatus;
use crate::lease::Ownership;
use crate::state::RunOutcome;
use async_trait::async_trait;
use std::sync::atomic::{AtomicU32, Ordering};
use tokio_util::sync::CancellationToken;

/// Panics on its first run, as a bug in a step would; merges after.
#[derive(Default)]
struct PanicsOnce {
    runs: AtomicU32,
}

#[async_trait]
impl Integrator for PanicsOnce {
    async fn integrate(&self, entry: &MergeEntry) -> RunOutcome {
        assert!(
            self.runs.fetch_add(1, Ordering::SeqCst) > 0,
            "a bug in the first run"
        );
        RunOutcome::Merged {
            merged: format!("m-{}", entry.branch),
            note: "fast-forward".to_string(),
            pr: None,
        }
    }
}

/// Another queue holds the landing lease, and never lets go.
struct LeaseElsewhere;

#[async_trait]
impl Integrator for LeaseElsewhere {
    async fn integrate(&self, _entry: &MergeEntry) -> RunOutcome {
        std::future::pending().await
    }

    async fn own_landing(&self) -> Ownership {
        Ownership::HeldBy {
            owner: "runner:elsewhere".to_string(),
            until: Utc::now() + chrono::Duration::minutes(10),
        }
    }
}

#[tokio::test]
async fn a_processor_that_panicked_starts_again_and_lands_the_entry() {
    let dir = tempfile::tempdir().unwrap();
    let queue = open(dir.path(), Arc::new(PanicsOnce::default())).await;
    queue.enqueue(request("a")).await.unwrap();
    let mut events = queue.subscribe();
    let cancel = CancellationToken::new();
    let running = tokio::spawn({
        let queue = queue.clone();
        let cancel = cancel.clone();
        async move { queue.run(cancel).await }
    });
    let landed = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let Ok(QueueEvent::Finished(entry)) = events.recv().await {
                return *entry;
            }
        }
    })
    .await
    .expect("the entry finished after the panic");
    cancel.cancel();
    running.await.unwrap();
    assert_eq!(landed.status, MergeStatus::Merged);
    assert_eq!(landed.attempts, 2, "the panicked run counts as one");
}

#[tokio::test]
async fn a_run_whose_end_was_never_saved_runs_again_on_the_live_processor() {
    let dir = tempfile::tempdir().unwrap();
    let recorder = Arc::new(Recorder::default());
    let queue = open(dir.path(), recorder.clone()).await;
    queue.enqueue(request("a")).await.unwrap();
    let (processor, _) = processor(&queue).await;
    // Claimed, as a run does, whose finish then failed to save.
    queue
        .change(|state| state.claim_next(Utc::now()))
        .await
        .unwrap();
    assert_eq!(queue.entries().await[0].status, MergeStatus::Running);

    let finished = processor.process_step().await.unwrap().unwrap_or_default();

    assert_eq!(finished.len(), 1, "the stranded entry ran again");
    assert_eq!(finished[0].status, MergeStatus::Merged);
    assert_eq!(*recorder.seen.lock().unwrap(), ["a"]);
}

#[tokio::test]
async fn a_queue_without_the_lease_still_puts_back_what_it_left_running() {
    let dir = tempfile::tempdir().unwrap();
    let queue = open(dir.path(), Arc::new(LeaseElsewhere)).await;
    queue.enqueue(request("a")).await.unwrap();
    // Left running by a hub that closed mid-run.
    queue
        .change(|state| state.claim_next(Utc::now()))
        .await
        .unwrap();
    let cancel = CancellationToken::new();
    let running = tokio::spawn({
        let queue = queue.clone();
        let cancel = cancel.clone();
        async move { queue.run(cancel).await }
    });
    let recovered = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if queue.entries().await[0].status == MergeStatus::Queued {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    cancel.cancel();
    running.await.unwrap();
    assert!(recovered.is_ok(), "the stale entry stayed running");
}
