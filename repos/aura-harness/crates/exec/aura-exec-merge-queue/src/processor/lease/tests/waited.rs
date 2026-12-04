//! The queue's lease calls are timed where the machine's watchdog reads
//! them ([`MergeQueue::renewal_waited`]): a stuck one shows how long it
//! has waited, whether it renews beside a run or claims between steps,
//! and a healthy queue shows none.

use super::super::super::tests::{open, processor, request};
use super::Landing;
use crate::entry::MergeEntry;
use crate::integrate::Integrator;
use crate::lease::Ownership;
use crate::processor::MergeQueue;
use crate::state::RunOutcome;
use async_trait::async_trait;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const TICK: Duration = Duration::from_millis(20);

/// Waits until `queue`'s lease call under way has waited `at_least`;
/// fails after 5 s.
async fn waits(queue: &MergeQueue, at_least: Duration) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while queue.renewal_waited() < at_least {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the stuck lease call didn't show: {:?}",
            queue.renewal_waited()
        );
        tokio::time::sleep(TICK).await;
    }
}

#[tokio::test]
async fn a_renewal_stuck_behind_the_landing_shows_its_wait() {
    let dir = tempfile::tempdir().unwrap();
    // The landing holds the lease's lock for good, as q824's push did.
    let landing = Landing::new(Duration::from_secs(3600), true);
    let queue = open(dir.path(), landing).await;
    queue.enqueue(request("a")).await.unwrap();
    assert_eq!(queue.renewal_waited(), Duration::ZERO);
    let (processor, _) = processor(&queue).await;

    let step = tokio::spawn(async move { processor.step_renewing_every(TICK, TICK).await });
    waits(&queue, Duration::from_millis(200)).await;

    step.abort();
    let _ = step.await;
    assert_eq!(
        queue.renewal_waited(),
        Duration::ZERO,
        "a renewal cut off ends with its step"
    );
}

/// Lands at once; its claims of the lease hang while `stuck`.
#[derive(Default)]
struct Claims {
    stuck: AtomicBool,
}

#[async_trait]
impl Integrator for Claims {
    async fn integrate(&self, entry: &MergeEntry) -> RunOutcome {
        RunOutcome::Merged {
            merged: format!("m-{}", entry.branch),
            note: "pushed".to_string(),
            pr: None,
        }
    }

    async fn own_landing(&self) -> Ownership {
        if self.stuck.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        Ownership::Owned
    }
}

#[tokio::test]
async fn a_claim_stuck_between_steps_shows_its_wait() {
    let dir = tempfile::tempdir().unwrap();
    let claims = Arc::new(Claims::default());
    claims.stuck.store(true, Ordering::SeqCst);
    let queue = open(dir.path(), Arc::clone(&claims) as Arc<dyn Integrator>).await;
    let cancel = CancellationToken::new();
    let running = tokio::spawn({
        let (queue, cancel) = (queue.clone(), cancel.clone());
        async move { queue.run(cancel).await }
    });

    waits(&queue, Duration::from_millis(200)).await;

    // The claim ignores the cancel; dropping the loop aborts it.
    running.abort();
    let _ = running.await;
}

#[tokio::test]
async fn a_healthy_queue_shows_no_wait() {
    let dir = tempfile::tempdir().unwrap();
    let claims = Arc::new(Claims::default());
    let queue = open(dir.path(), Arc::clone(&claims) as Arc<dyn Integrator>).await;
    queue.enqueue(request("a")).await.unwrap();
    queue.enqueue(request("b")).await.unwrap();
    let cancel = CancellationToken::new();
    let running = tokio::spawn({
        let (queue, cancel) = (queue.clone(), cancel.clone());
        async move { queue.run(cancel).await }
    });

    // Its claims and landings come and go; none is left waiting.
    let deadline = tokio::time::Instant::now() + Duration::from_millis(500);
    while tokio::time::Instant::now() < deadline {
        assert!(
            queue.renewal_waited() < Duration::from_millis(100),
            "{:?}",
            queue.renewal_waited()
        );
        tokio::time::sleep(TICK).await;
    }

    cancel.cancel();
    running.await.unwrap();
    assert_eq!(queue.renewal_waited(), Duration::ZERO);
}
