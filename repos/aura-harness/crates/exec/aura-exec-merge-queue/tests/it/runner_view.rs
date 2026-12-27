//! The hub as a view of its cloud runner (`docs/aura-in-the-cloud.md`
//! P8): the agents' notices are made from the runner's page, and a runner
//! that can't be reached, however long, never gives the hub the queue.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use aura_exec_merge_queue::lease::{LeaseTimes, RemoteLease};
use aura_exec_merge_queue::runner::{
    EnqueueAnswer, EnqueueRequest, LinkState, RunnerApi, RunnerError, RunnerLink, RunnerPage,
    RunnerSpec,
};
use aura_exec_merge_queue::{
    Integrator, Limits, MergeEntry, MergeQueue, MergeRequest, MergeStatus, Origin, QueueEvent,
    QueueState, QueuedPush, RepoPaths, RunOutcome,
};
use chrono::Utc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const OWNER: &str = "runner:r1";

/// A runner whose page is a fixture the test edits, behind a network the
/// test can take down.
#[derive(Default)]
struct Fixture {
    state: Mutex<QueueState>,
    down: AtomicBool,
    reject_a: AtomicBool,
}

impl Fixture {
    fn up(&self) -> Result<(), RunnerError> {
        if self.down.load(Ordering::SeqCst) {
            return Err(RunnerError("connection refused".to_string()));
        }
        Ok(())
    }

    /// End the entry of `branch` as `status`, as the runner would.
    fn finish(&self, branch: &str, status: MergeStatus) {
        let now = Utc::now();
        let mut state = self.state.lock().unwrap();
        let entry = state
            .entries
            .iter_mut()
            .find(|entry| entry.branch == branch)
            .unwrap();
        entry.status = status;
        entry.started_at = Some(now);
        entry.finished_at = Some(now);
        entry.updated_at = Some(now);
        if status == MergeStatus::Merged {
            entry.merged = Some("5eed".to_string());
        } else {
            entry.detail = Some("cargo test failed".to_string());
        }
    }

    fn branches(&self) -> Vec<String> {
        let state = self.state.lock().unwrap();
        state.entries.iter().map(|e| e.branch.clone()).collect()
    }
}

#[async_trait::async_trait]
impl RunnerApi for Fixture {
    async fn start(&self, _spec: &RunnerSpec) -> Result<RunnerPage, RunnerError> {
        self.page(0).await
    }
    async fn enqueue(&self, request: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError> {
        self.up()?;
        if self.reject_a.load(Ordering::SeqCst) && request.request.push.branch == "aura/a" {
            return Err(RunnerError("submission unavailable".into()));
        }
        let mut state = self.state.lock().unwrap();
        let enqueued = state.enqueue(request.request.clone(), Utc::now());
        Ok(EnqueueAnswer::from(&enqueued))
    }
    async fn page(&self, _finished: usize) -> Result<RunnerPage, RunnerError> {
        self.up()?;
        Ok(RunnerPage {
            entries: self.state.lock().unwrap().entries.clone(),
            owner: OWNER.to_string(),
            ..RunnerPage::default()
        })
    }
    async fn handoff(&self, _entries: Vec<MergeEntry>) -> Result<usize, RunnerError> {
        Err(RunnerError("no hand-back in these tests".to_string()))
    }
    async fn release(&self) -> Result<RunnerPage, RunnerError> {
        Err(RunnerError("no release in these tests".to_string()))
    }
}

/// Lands nothing: a view's queue never runs its integrator.
struct Never;

#[async_trait::async_trait]
impl Integrator for Never {
    async fn integrate(&self, _entry: &MergeEntry) -> RunOutcome {
        std::future::pending().await
    }
}

fn push(branch: &str, head: &str) -> MergeRequest {
    MergeRequest {
        push: QueuedPush {
            branch: branch.to_string(),
            head: head.to_string(),
            remote: Some("origin".to_string()),
        },
        origin: Origin::default(),
    }
}

struct View {
    _dir: tempfile::TempDir,
    hub: MergeQueue,
    runner: Arc<Fixture>,
    gate: Arc<AtomicBool>,
    link: RunnerLink,
}

/// The hub's queue as a view of a fixture runner, its gate shut.
async fn view() -> View {
    let dir = tempfile::tempdir().unwrap();
    let repo = RepoPaths::new(
        dir.path().to_path_buf(),
        dir.path().join(".git"),
        &dir.path().join("w"),
    );
    let hub = MergeQueue::open(repo, Arc::new(Never), Limits::default())
        .await
        .unwrap();
    let runner = Arc::new(Fixture::default());
    let gate = Arc::new(AtomicBool::new(false));
    let lease = RemoteLease::new(
        dir.path().to_path_buf(),
        "origin",
        "hub:h1",
        LeaseTimes::default(),
    )
    .with_takeover_gate(Arc::clone(&gate));
    let link = RunnerLink::new(
        Arc::clone(&runner) as Arc<dyn RunnerApi>,
        hub.clone(),
        Arc::new(lease),
        Arc::clone(&gate),
    );
    View {
        _dir: dir,
        hub,
        runner,
        gate,
        link,
    }
}

/// The finishes announced on the hub's queue since `events` was made.
fn finishes(
    events: &mut tokio::sync::broadcast::Receiver<QueueEvent>,
) -> Vec<(String, MergeStatus)> {
    std::iter::from_fn(|| events.try_recv().ok())
        .filter_map(|event| match event {
            QueueEvent::Finished(entry) => Some((entry.branch, entry.status)),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn the_agents_notices_are_made_from_the_runners_page() {
    let view = view().await;
    let mut events = view.hub.subscribe();
    view.link.forward(push("aura/a", "a1")).await.unwrap();
    view.link.forward(push("aura/b", "b1")).await.unwrap();
    assert_eq!(view.link.sync(10).await, LinkState::Runner);
    assert!(finishes(&mut events).is_empty(), "nothing ended yet");

    view.runner.finish("aura/a", MergeStatus::Merged);
    view.runner.finish("aura/b", MergeStatus::Failed);
    assert_eq!(view.link.sync(10).await, LinkState::Runner);

    assert_eq!(
        finishes(&mut events),
        [
            ("aura/a".to_string(), MergeStatus::Merged),
            ("aura/b".to_string(), MergeStatus::Failed)
        ],
        "each agent hears its merge's end once, from the runner's page"
    );
    assert_eq!(view.link.sync(10).await, LinkState::Runner);
    assert!(finishes(&mut events).is_empty(), "and only once");
    let merged = view.hub.entries().await;
    let a = merged.iter().find(|e| e.branch == "aura/a").unwrap();
    assert_eq!(a.merged.as_deref(), Some("5eed"));
}

#[tokio::test]
async fn an_unreachable_runner_keeps_merges_waiting_and_never_opens_the_gate() {
    let view = view().await;
    view.runner.down.store(true, Ordering::SeqCst);
    view.link.forward(push("aura/a", "a1")).await.unwrap();

    for misses in 1..=50 {
        assert_eq!(view.link.sync(10).await, LinkState::Unreachable { misses });
    }
    assert!(!view.gate.load(Ordering::SeqCst), "no miss opens the gate");
    assert!(!view.link.is_stopped());
    let waiting = view.hub.entries().await;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].status, MergeStatus::Queued, "the push waits");
    assert!(view.link.last_error().is_some(), "and says why");

    // Back: the push the hub kept reaches the runner on the next poll.
    view.runner.down.store(false, Ordering::SeqCst);
    assert_eq!(view.link.sync(10).await, LinkState::Runner);
    assert_eq!(view.runner.branches(), ["aura/a"]);
    assert!(view.link.last_error().is_none());
    assert!(!view.gate.load(Ordering::SeqCst));
}

#[tokio::test]
async fn a_restarted_follower_resends_its_new_head_even_if_the_runner_reused_its_id() {
    for finished in [false, true] {
        let view = view().await;
        view.link.forward(push("aura/a", "a1")).await.unwrap();
        view.runner.down.store(true, Ordering::SeqCst);
        // The hub still sees q1 waiting. The runner can start or even
        // finish q1 while the hub updates its own q1 to the next head.
        view.link.forward(push("aura/a", "a2")).await.unwrap();
        {
            let mut state = view.runner.state.lock().unwrap();
            let run = state.claim_next(Utc::now()).unwrap();
            assert_eq!(run.head, "a1");
        }
        if finished {
            view.runner.finish("aura/a", MergeStatus::Merged);
        }
        let hub =
            MergeQueue::open_follower(view.hub.repo().clone(), Arc::new(Never), Limits::default())
                .await
                .unwrap();
        let link = RunnerLink::new(
            view.runner.clone(),
            hub.clone(),
            view.link.lease().clone(),
            view.gate.clone(),
        );
        view.runner.down.store(false, Ordering::SeqCst);
        for _ in 0..2 {
            assert_eq!(link.poll_follower(10).await.state, LinkState::Runner);
            assert!(!view.gate.load(Ordering::SeqCst));
            let entries = view.runner.state.lock().unwrap().entries.clone();
            assert_eq!(entries.len(), 2, "{entries:?}");
            assert_eq!(entries[0].head, "a1");
            assert_eq!(entries[1].head, "a2");
            assert_eq!(entries[1].status, MergeStatus::Queued);
        }
        let entries = hub.entries().await;
        assert_eq!(entries.len(), 2);
        assert_ne!(entries[0].id, entries[1].id);
        assert!(entries
            .iter()
            .any(|e| e.head == "a2" && e.status == MergeStatus::Queued));
    }
}

#[tokio::test]
async fn healthy_pages_do_not_hide_failed_submissions() {
    let view = view().await;
    view.runner.reject_a.store(true, Ordering::SeqCst);
    view.link.forward(push("aura/a", "a1")).await.unwrap();
    // A different push is only in the hub journal when it reconnects.
    // The refused entry must not starve that independent branch.
    view.hub.enqueue(push("aura/b", "b1")).await.unwrap();
    for misses in 1..=3 {
        assert_eq!(
            view.link.poll_follower(10).await.state,
            LinkState::Unreachable { misses }
        );
        assert!(view
            .link
            .last_error()
            .unwrap()
            .contains("submission unavailable"));
        assert!(!view.gate.load(Ordering::SeqCst));
        assert_eq!(view.runner.branches(), ["aura/b"]);
    }
    view.runner.reject_a.store(false, Ordering::SeqCst);
    for _ in 0..2 {
        assert_eq!(view.link.poll_follower(10).await.state, LinkState::Runner);
        assert_eq!(view.runner.branches(), ["aura/b", "aura/a"]);
        assert!(view.link.last_error().is_none());
    }
}
