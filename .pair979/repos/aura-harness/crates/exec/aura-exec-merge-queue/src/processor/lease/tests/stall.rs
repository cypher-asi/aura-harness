//! A run that stops moving outside its checks is cut off, and the queue
//! goes on: the hang behind q824 and q844 on 2026-12-03 (a run that had
//! pushed its landing and never ended) can't hold the queue any more.

use super::super::super::tests::{processor, repo, request};
use crate::entry::{MergeEntry, MergeStatus};
use crate::error::QueueError;
use crate::integrate::Integrator;
use crate::live::{Feed, Stage};
use crate::processor::{Limits, MergeQueue};
use crate::state::RunOutcome;
use async_trait::async_trait;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const TICK: Duration = Duration::from_millis(20);

/// Enters `stage` and stays there for `stays`, then lands.
struct InStage {
    feed: Feed,
    stage: Stage,
    stays: Duration,
}

impl InStage {
    fn new(stage: Stage, stays: Duration) -> Arc<Self> {
        Arc::new(Self {
            feed: Feed::new(),
            stage,
            stays,
        })
    }
}

#[async_trait]
impl Integrator for InStage {
    async fn integrate(&self, entry: &MergeEntry) -> RunOutcome {
        self.feed.begin(std::slice::from_ref(entry));
        self.feed.stage(self.stage, "working");
        tokio::time::sleep(self.stays).await;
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

async fn open_stalling(dir: &std::path::Path, integrator: Arc<InStage>) -> MergeQueue {
    let limits = Limits {
        stall: Duration::from_millis(100),
        ..Limits::default()
    };
    MergeQueue::open(repo(dir), integrator, limits)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_run_stuck_landing_is_cut_off_and_its_entry_goes_back() {
    let dir = tempfile::tempdir().unwrap();
    let stuck = InStage::new(Stage::Land, Duration::from_secs(3600));
    let queue = open_stalling(dir.path(), stuck).await;
    queue.enqueue(request("a")).await.unwrap();
    let (processor, _) = processor(&queue).await;

    let step = tokio::time::timeout(
        Duration::from_secs(5),
        processor.step_renewing_every(TICK, TICK),
    )
    .await
    .expect("the stuck run was cut off rather than waited on");
    assert!(
        matches!(&step, Err(QueueError::Stalled(why)) if why.contains("land")),
        "{step:?}"
    );

    processor.recover().await.unwrap();
    let entries = queue.entries().await;
    assert_eq!(entries[0].status, MergeStatus::Queued, "back in its place");
}

#[tokio::test]
async fn a_long_check_is_never_cut_off_for_stalling() {
    let dir = tempfile::tempdir().unwrap();
    let testing = InStage::new(Stage::Test, Duration::from_millis(400));
    let queue = open_stalling(dir.path(), testing).await;
    queue.enqueue(request("a")).await.unwrap();
    let (processor, _) = processor(&queue).await;

    let step = processor.step_renewing_every(TICK, TICK).await;
    assert_eq!(step.unwrap().unwrap()[0].status, MergeStatus::Merged);
}

#[tokio::test]
async fn the_loop_puts_a_stalled_run_back_and_goes_on_until_it_fails() {
    let dir = tempfile::tempdir().unwrap();
    let stuck = InStage::new(Stage::Merge, Duration::from_secs(3600));
    let queue = open_stalling(dir.path(), stuck).await;
    queue.enqueue(request("a")).await.unwrap();

    let cancel = CancellationToken::new();
    let running = tokio::spawn({
        let (queue, cancel) = (queue.clone(), cancel.clone());
        async move { queue.run(cancel).await }
    });
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    let failed = loop {
        let entries = queue.entries().await;
        if entries[0].status == MergeStatus::Failed {
            break entries[0].clone();
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the queue kept the stalled entry: {:?}",
            entries[0].status
        );
        tokio::time::sleep(TICK).await;
    };
    cancel.cancel();
    running.await.unwrap();
    assert!(
        failed.attempts >= Limits::default().max_attempts,
        "{failed:?}"
    );
}
