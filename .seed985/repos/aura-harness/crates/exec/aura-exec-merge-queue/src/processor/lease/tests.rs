//! A lease renewal never stops the run it renews for: due while the
//! landing push holds the lease's lock, it waits beside the run instead
//! of in its place (q824 on 2026-12-03). A run stuck outside its checks
//! is cut off and its entry goes back, so the queue never hangs on it.

mod backoff;
mod stall;
mod waited;

use super::super::tests::{open, processor, request};
use super::*;
use crate::entry::MergeStatus;
use crate::integrate::Integrator;
use crate::state::RunOutcome;
use async_trait::async_trait;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use tokio::sync::Mutex;

/// Lands every entry after `hold`, holding `lock` all along when
/// `locks`, as the fenced push holds the lease's; its renewals take the
/// same lock, as `RemoteLease::claim` does.
struct Landing {
    lock: Arc<Mutex<()>>,
    hold: Duration,
    locks: bool,
    renewals: AtomicU32,
    /// Renewals that found the lock held by the landing
    contended: AtomicU32,
}

impl Landing {
    fn new(hold: Duration, locks: bool) -> Arc<Self> {
        Arc::new(Self {
            lock: Arc::new(Mutex::new(())),
            hold,
            locks,
            renewals: AtomicU32::new(0),
            contended: AtomicU32::new(0),
        })
    }
}

#[async_trait]
impl Integrator for Landing {
    async fn integrate(&self, entry: &MergeEntry) -> RunOutcome {
        let _held = if self.locks {
            Some(self.lock.lock().await)
        } else {
            None
        };
        tokio::time::sleep(self.hold).await;
        RunOutcome::Merged {
            merged: format!("m-{}", entry.branch),
            note: "pushed".to_string(),
            pr: None,
        }
    }

    async fn own_landing(&self) -> Ownership {
        self.renewals.fetch_add(1, Ordering::SeqCst);
        if self.lock.try_lock().is_err() {
            self.contended.fetch_add(1, Ordering::SeqCst);
            let _waited = self.lock.lock().await;
        }
        Ownership::Owned
    }
}

/// Run one step of a queue holding branch `a`, renewing every 20 ms;
/// what it finished, or `None` when it didn't end within 10 s.
async fn step_with(landing: Arc<Landing>) -> (Option<Vec<MergeEntry>>, Vec<MergeEntry>) {
    let dir = tempfile::tempdir().unwrap();
    let queue = open(dir.path(), landing).await;
    queue.enqueue(request("a")).await.unwrap();
    let (processor, _) = processor(&queue).await;
    let every = Duration::from_millis(20);
    let step = processor.step_renewing_every(every, every);
    let done = tokio::time::timeout(Duration::from_secs(10), step).await;
    let finished = done.ok().map(|step| step.unwrap().unwrap_or_default());
    (finished, queue.entries().await)
}

#[tokio::test]
async fn a_renewal_due_while_the_landing_holds_the_lease_never_stops_the_run() {
    let landing = Landing::new(Duration::from_millis(300), true);
    let (finished, entries) = step_with(Arc::clone(&landing)).await;

    let finished = finished.expect("the step ended; it hung on its own renewal");
    assert_eq!(finished.len(), 1);
    assert_eq!(entries[0].status, MergeStatus::Merged);
    assert!(
        landing.contended.load(Ordering::SeqCst) >= 1,
        "a renewal came due while the landing held the lock"
    );
}

#[tokio::test]
async fn renewals_go_on_while_a_long_run_holds_no_lock() {
    let landing = Landing::new(Duration::from_millis(200), false);
    let (finished, entries) = step_with(Arc::clone(&landing)).await;

    assert!(finished.is_some(), "the step ended");
    assert_eq!(entries[0].status, MergeStatus::Merged);
    assert!(
        landing.renewals.load(Ordering::SeqCst) >= 3,
        "renewed {} times",
        landing.renewals.load(Ordering::SeqCst)
    );
    assert_eq!(landing.contended.load(Ordering::SeqCst), 0);
}
