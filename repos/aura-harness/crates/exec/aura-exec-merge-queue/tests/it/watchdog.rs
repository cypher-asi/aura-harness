//! The processor's renewal watchdog: a run whose lease renewal waits for
//! good (the landing push holding the lease's lock and never ending, as
//! in q824 and q844) is cut off once the renewal waited 10 minutes, well
//! before the 30 minute step limit, and the entry lands once; a long run
//! that renews its lease all along is left alone.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use async_trait::async_trait;
use aura_exec_merge_queue::lease::Ownership;
use aura_exec_merge_queue::{
    Integrator, Limits, MergeEntry, MergeQueue, MergeRequest, MergeStatus, Origin, QueuedPush,
    RepoPaths, RunOutcome,
};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

/// Lands like the fenced push: its run takes the lease's lock, and its
/// renewals take the same lock, as `RemoteLease` does.
struct Landing {
    lock: Mutex<()>,
    /// The first run pushes, then never ends, holding the lock (`true`),
    /// or runs `run_for` without the lock (`false`)
    hangs_after_push: bool,
    run_for: Duration,
    pushed: AtomicBool,
    pushes: AtomicU32,
    runs: AtomicU32,
    renewals: AtomicU32,
}

impl Landing {
    fn new(hangs_after_push: bool, run_for: Duration) -> Arc<Self> {
        Arc::new(Self {
            lock: Mutex::new(()),
            hangs_after_push,
            run_for,
            pushed: AtomicBool::new(false),
            pushes: AtomicU32::new(0),
            runs: AtomicU32::new(0),
            renewals: AtomicU32::new(0),
        })
    }

    fn merged(entry: &MergeEntry, note: &str) -> RunOutcome {
        RunOutcome::Merged {
            merged: format!("m-{}", entry.branch),
            note: note.to_string(),
            pr: None,
        }
    }
}

#[async_trait]
impl Integrator for Landing {
    async fn integrate(&self, entry: &MergeEntry) -> RunOutcome {
        self.runs.fetch_add(1, Ordering::SeqCst);
        if self.pushed.load(Ordering::SeqCst) {
            // The head is on the target already: recorded, not pushed.
            return Self::merged(entry, "landed already");
        }
        if !self.hangs_after_push {
            tokio::time::sleep(self.run_for).await;
            self.pushes.fetch_add(1, Ordering::SeqCst);
            return Self::merged(entry, "pushed");
        }
        let _held = self.lock.lock().await;
        self.pushes.fetch_add(1, Ordering::SeqCst);
        self.pushed.store(true, Ordering::SeqCst);
        // GitHub took the push; git never tells the run.
        std::future::pending().await
    }

    async fn own_landing(&self) -> Ownership {
        self.renewals.fetch_add(1, Ordering::SeqCst);
        let _waited = self.lock.lock().await;
        Ownership::Owned
    }
}

fn request(branch: &str) -> MergeRequest {
    MergeRequest {
        push: QueuedPush {
            branch: branch.to_string(),
            head: format!("h-{branch}"),
            remote: Some("origin".to_string()),
        },
        origin: Origin::default(),
    }
}

/// Run a queue over `landing` with `limits` and `a` queued until `a`
/// finishes or `within` of the paused clock passes; `a` as it was then.
async fn run_until_finished(landing: Arc<Landing>, limits: Limits, within: Duration) -> MergeEntry {
    let dir = tempfile::tempdir().unwrap();
    let repo = RepoPaths::new(
        dir.path().to_path_buf(),
        dir.path().join(".git"),
        &dir.path().join("work"),
    );
    let queue = MergeQueue::open(repo, landing, limits).await.unwrap();
    queue.enqueue(request("a")).await.unwrap();
    let cancel = CancellationToken::new();
    let running = tokio::spawn({
        let (queue, cancel) = (queue.clone(), cancel.clone());
        async move { queue.run(cancel).await }
    });
    let deadline = tokio::time::Instant::now() + within;
    let entry = loop {
        let entry = queue.entries().await.into_iter().next().unwrap();
        if entry.status.is_finished() || tokio::time::Instant::now() >= deadline {
            break entry;
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    };
    cancel.cancel();
    running.await.unwrap();
    entry
}

#[tokio::test(start_paused = true)]
async fn a_landing_push_that_never_ends_is_abandoned_and_the_entry_lands_once() {
    let landing = Landing::new(true, Duration::ZERO);

    // Merged within 15 minutes: the first renewal is due at 1, and waits
    // 10. The step limit alone would wait 30.
    let within = Duration::from_secs(15 * 60);
    let entry = run_until_finished(Arc::clone(&landing), Limits::default(), within).await;

    assert_eq!(
        entry.status,
        MergeStatus::Merged,
        "the stuck run was not cut off in time: {entry:?}"
    );
    assert_eq!(landing.pushes.load(Ordering::SeqCst), 1, "pushed once");
    assert_eq!(
        landing.runs.load(Ordering::SeqCst),
        2,
        "run again after the stall"
    );
}

#[tokio::test(start_paused = true)]
async fn a_long_run_that_renews_its_lease_is_never_abandoned() {
    let landing = Landing::new(false, Duration::from_secs(45 * 60));

    // The run reports no step, so the step limit is set out of the way.
    let limits = Limits {
        stall: Duration::from_secs(3 * 60 * 60),
        ..Limits::default()
    };
    let within = Duration::from_secs(60 * 60);
    let entry = run_until_finished(Arc::clone(&landing), limits, within).await;

    assert_eq!(entry.status, MergeStatus::Merged, "{entry:?}");
    assert_eq!(landing.runs.load(Ordering::SeqCst), 1, "never cut off");
    assert_eq!(landing.pushes.load(Ordering::SeqCst), 1);
    assert!(
        landing.renewals.load(Ordering::SeqCst) >= 40,
        "renewed {} times",
        landing.renewals.load(Ordering::SeqCst)
    );
}
