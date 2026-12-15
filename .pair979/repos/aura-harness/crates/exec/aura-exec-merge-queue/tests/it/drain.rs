//! Draining a queue: the run under way finishes, nothing else starts
//! until the drain ends or its hold runs out, and the queue says when it
//! is drained, so its runner can take a newer build between entries.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support::*;
use async_trait::async_trait;
use aura_exec_merge_queue::lease::LeaseTimes;
use aura_exec_merge_queue::runner::{QueueRunner, RunnerApi, RunnerSpec};
use aura_exec_merge_queue::{Integrator, MergeEntry, QueuedPush, RunOutcome};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const MIN: Duration = Duration::from_secs(60);

/// Lands every entry after a minute.
struct Minute;

#[async_trait]
impl Integrator for Minute {
    async fn integrate(&self, entry: &MergeEntry) -> RunOutcome {
        tokio::time::sleep(MIN).await;
        RunOutcome::Merged {
            merged: format!("m-{}", entry.branch),
            note: "pushed".to_string(),
            pr: None,
        }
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

/// A queue over [`Minute`] with `a` then `b` queued, running.
struct Running {
    queue: MergeQueue,
    cancel: CancellationToken,
    task: tokio::task::JoinHandle<()>,
    _dir: tempfile::TempDir,
}

impl Running {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let repo = RepoPaths::new(
            dir.path().to_path_buf(),
            dir.path().join(".git"),
            &dir.path().join("work"),
        );
        let queue = MergeQueue::open(repo, Arc::new(Minute), Limits::default())
            .await
            .unwrap();
        queue.enqueue(request("a")).await.unwrap();
        queue.enqueue(request("b")).await.unwrap();
        let cancel = CancellationToken::new();
        let task = tokio::spawn({
            let (queue, cancel) = (queue.clone(), cancel.clone());
            async move { queue.run(cancel).await }
        });
        Self {
            queue,
            cancel,
            task,
            _dir: dir,
        }
    }

    async fn status(&self, branch: &str) -> MergeStatus {
        let entries = self.queue.entries().await;
        entries
            .iter()
            .find(|entry| entry.branch == branch)
            .unwrap()
            .status
    }

    /// Wait on the paused clock until `done` holds; `false` after `within`.
    async fn until(&self, within: Duration, done: impl AsyncFn(&Self) -> bool) -> bool {
        let deadline = tokio::time::Instant::now() + within;
        while tokio::time::Instant::now() < deadline {
            if done(self).await {
                return true;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        false
    }

    async fn stop(self) {
        self.cancel.cancel();
        self.task.await.unwrap();
    }
}

/// `a` runs, a drain of `hold` is asked, and `a` finishes: the queue is
/// drained, with `b` waiting.
async fn drained_after_a(hold: Duration) -> Running {
    let running = Running::start().await;
    let a_runs = running
        .until(MIN, async |r| r.status("a").await == MergeStatus::Running)
        .await;
    assert!(a_runs);
    assert!(!running.queue.drain_for(hold), "not drained while a runs");
    let drained = running.until(5 * MIN, async |r| r.queue.drained()).await;
    assert!(drained, "drained once a finished");
    assert_eq!(running.status("a").await, MergeStatus::Merged, "a finished");
    assert_eq!(running.status("b").await, MergeStatus::Queued);
    running
}

#[tokio::test(start_paused = true)]
async fn a_drain_lets_the_run_under_way_finish_and_starts_nothing_until_it_ends() {
    let running = drained_after_a(30 * MIN).await;
    tokio::time::sleep(10 * MIN).await;
    assert_eq!(running.status("b").await, MergeStatus::Queued, "b waits");
    assert!(running.queue.drained());

    running.queue.drain_for(Duration::ZERO);

    let merged = running
        .until(3 * MIN, async |r| {
            r.status("b").await == MergeStatus::Merged
        })
        .await;
    assert!(merged, "b lands once the drain ends");
    assert!(!running.queue.drained());
    running.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_drain_nobody_renews_runs_out_and_the_queue_goes_on() {
    let running = drained_after_a(5 * MIN).await;
    tokio::time::sleep(2 * MIN).await;
    assert_eq!(running.status("b").await, MergeStatus::Queued, "b waits");

    let merged = running
        .until(10 * MIN, async |r| {
            r.status("b").await == MergeStatus::Merged
        })
        .await;
    assert!(merged, "b lands once the hold ran out");
    assert!(!running.queue.drained());
    running.stop().await;
}

/// Wait until `branch`'s entry is `status`; `false` after `within`.
async fn reaches(
    runner: &QueueRunner,
    branch: &str,
    status: MergeStatus,
    within: Duration,
) -> bool {
    let deadline = std::time::Instant::now() + within;
    while std::time::Instant::now() < deadline {
        let page = runner.page(100).await;
        if page
            .entries
            .iter()
            .any(|entry| entry.branch == branch && entry.status == status)
        {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

#[tokio::test]
async fn a_drained_runner_says_so_and_lands_what_waited_once_the_drain_ends() {
    if !has_git() {
        return;
    }
    let world = world();
    let agent = &world.agent;
    git(agent, &["checkout", "-q", "-B", "setup", "origin/main"]);
    std::fs::create_dir_all(agent.join(".aura")).unwrap();
    commit(agent, ".aura/merge-queue.toml", "test = 'true'\n");
    git(agent, &["push", "-q", "origin", "setup:main"]);
    let spec = RunnerSpec {
        repository_id: None,
        repo: world.hub.clone(),
        work: world.root.path().join("runner-work"),
        remote: "origin".to_string(),
        owner: "runner:test".to_string(),
        checks: aura_exec_merge_queue::runner::CheckConfinement::Unconfined,
    };
    let runner = QueueRunner::start(spec, None, LeaseTimes::default())
        .await
        .unwrap();

    let drained = RunnerApi::drain(&runner, 10 * MIN).await.unwrap();
    assert!(drained, "an idle runner is drained at once");
    assert!(runner.page(0).await.drained);
    runner
        .enqueue(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    let ran = reaches(
        &runner,
        "aura/a",
        MergeStatus::Running,
        Duration::from_secs(3),
    )
    .await;
    assert!(!ran, "nothing starts while drained");

    assert!(!RunnerApi::drain(&runner, Duration::ZERO).await.unwrap());
    let landed = reaches(&runner, "aura/a", MergeStatus::Merged, MIN).await;
    runner.stop().await;

    assert!(landed, "it landed once the drain ended");
    assert!(!runner.page(0).await.drained);
}
