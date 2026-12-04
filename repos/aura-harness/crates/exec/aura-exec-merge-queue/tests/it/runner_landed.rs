//! A cloud runner that lands a run and then stops, before it saves the
//! run as merged: it keeps answering polls with the run under test. The
//! hub sees the run's head on the target and, a poll later, records it
//! merged with the merge commit that landed it, so the entries behind it
//! move on.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support::*;
use aura_exec_merge_queue::lease::{LeaseTimes, RemoteLease};
use aura_exec_merge_queue::runner::{
    EnqueueAnswer, EnqueueRequest, LinkState, RunnerApi, RunnerError, RunnerLink, RunnerPage,
    RunnerSpec,
};
use aura_exec_merge_queue::{MergeEntry, QueueEvent, QueueState};
use chrono::Utc;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

const OWNER: &str = "runner:r1";

/// A runner that starts each run it gets and never finishes one.
#[derive(Default)]
struct Wedged {
    state: Mutex<QueueState>,
}

#[async_trait::async_trait]
impl RunnerApi for Wedged {
    async fn start(&self, _spec: &RunnerSpec) -> Result<RunnerPage, RunnerError> {
        self.page(0).await
    }
    async fn enqueue(&self, request: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError> {
        let mut state = self.state.lock().unwrap();
        let enqueued = state.enqueue(request.request.clone(), Utc::now());
        state.claim_next(Utc::now());
        Ok(EnqueueAnswer::from(&enqueued))
    }
    async fn page(&self, _finished: usize) -> Result<RunnerPage, RunnerError> {
        Ok(RunnerPage {
            entries: self.state.lock().unwrap().entries.clone(),
            owner: OWNER.to_string(),
            ..RunnerPage::default()
        })
    }
    async fn handoff(&self, _entries: Vec<MergeEntry>) -> Result<usize, RunnerError> {
        Ok(0)
    }
    async fn release(&self) -> Result<RunnerPage, RunnerError> {
        self.page(0).await
    }
}

/// The hub's queue for `world`, linked to `runner` with its gate shut.
async fn hub(world: &World, runner: Arc<Wedged>) -> (MergeQueue, RunnerLink) {
    let repo = repo(world).await;
    let gate = Arc::new(AtomicBool::new(false));
    let lease = Arc::new(
        RemoteLease::new(repo.top.clone(), "origin", "hub:h1", LeaseTimes::default())
            .with_takeover_gate(Arc::clone(&gate)),
    );
    let integrator = GitIntegrator::new(repo.clone(), QueueConfig::unchecked("main"))
        .with_lease(Arc::clone(&lease));
    let queue = MergeQueue::open(repo, Arc::new(integrator), Limits::default())
        .await
        .unwrap();
    let link = RunnerLink::new(runner, queue.clone(), lease, gate);
    (queue, link)
}

async fn entry_of(queue: &MergeQueue, branch: &str) -> MergeEntry {
    let entries = queue.entries().await;
    entries.into_iter().find(|e| e.branch == branch).unwrap()
}

/// The runner's landing, made by hand: `branch` merged into origin's
/// main with a merge commit, then one more commit on main. Returns the
/// merge commit.
fn land_by_hand(world: &World, branch: &str) -> String {
    let agent = &world.agent;
    git(agent, &["fetch", "-q", "origin"]);
    git(agent, &["checkout", "-q", "-B", "main", "origin/main"]);
    let message = format!("Merge {branch} through the merge queue");
    git(
        agent,
        &[
            "merge",
            "-q",
            "--no-ff",
            "-m",
            &message,
            &format!("origin/{branch}"),
        ],
    );
    let merge = git(agent, &["rev-parse", "HEAD"]);
    commit(agent, "after.txt", "after\n");
    git(agent, &["push", "-q", "origin", "main"]);
    merge
}

#[tokio::test]
async fn a_run_the_runner_landed_but_never_reported_is_merged_on_the_hub() {
    if !has_git() {
        return;
    }
    let world = world();
    let runner = Arc::new(Wedged::default());
    let (queue, link) = hub(&world, Arc::clone(&runner)).await;
    link.forward(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    for _ in 0..2 {
        assert_eq!(link.sync(10).await, LinkState::Runner);
    }
    let testing = entry_of(&queue, "aura/a").await;
    assert_eq!(testing.status, MergeStatus::Running, "not on main yet");
    assert_eq!(testing.tested_by.as_deref(), Some(OWNER));

    let merge = land_by_hand(&world, "aura/a");
    let mut events = queue.subscribe();
    assert_eq!(link.sync(10).await, LinkState::Runner);
    let seen = entry_of(&queue, "aura/a").await;
    assert_eq!(
        seen.status,
        MergeStatus::Running,
        "the runner gets a poll to say so"
    );
    assert_eq!(link.sync(10).await, LinkState::Runner);

    let landed = entry_of(&queue, "aura/a").await;
    assert_eq!(landed.status, MergeStatus::Merged, "{:?}", landed.detail);
    assert_eq!(
        landed.merged.as_deref(),
        Some(merge.as_str()),
        "the merge, not the tip"
    );
    assert_eq!(landed.tested_by.as_deref(), Some(OWNER), "it ran there");
    let detail = landed.detail.clone().unwrap_or_default();
    assert!(detail.contains("never reported"), "{detail}");
    let finished = std::iter::from_fn(|| events.try_recv().ok())
        .any(|event| matches!(event, QueueEvent::Finished(entry) if entry.id == landed.id));
    assert!(finished, "announced as finished");

    // The runner still reports it running: it stays merged.
    assert_eq!(link.sync(10).await, LinkState::Runner);
    assert_eq!(entry_of(&queue, "aura/a").await, landed);
}
