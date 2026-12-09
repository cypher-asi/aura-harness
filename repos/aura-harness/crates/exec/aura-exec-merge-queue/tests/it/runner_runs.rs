//! The hub keeps a copy of its runner's run record: each run its runner's
//! page carries is mirrored once, naming the runner, and a reopened hub
//! still reads them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use aura_exec_merge_queue::lease::{LeaseTimes, RemoteLease};
use aura_exec_merge_queue::runner::{
    EnqueueAnswer, EnqueueRequest, RunnerApi, RunnerError, RunnerLink, RunnerPage, RunnerSpec,
};
use aura_exec_merge_queue::{
    Integrator, Limits, MergeEntry, MergeQueue, RepoPaths, RunCause, RunKind, RunOutcome,
    RunRecord, RunResult,
};
use chrono::{TimeZone, Utc};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

const OWNER: &str = "runner:r1";

/// A runner whose run record the test writes by hand.
#[derive(Default)]
struct Recorded {
    /// Newest first, as a page carries them
    runs: Mutex<Vec<RunRecord>>,
}

#[async_trait::async_trait]
impl RunnerApi for Recorded {
    async fn start(&self, _spec: &RunnerSpec) -> Result<RunnerPage, RunnerError> {
        self.page(0).await
    }
    async fn enqueue(&self, _request: &EnqueueRequest) -> Result<EnqueueAnswer, RunnerError> {
        Err(RunnerError("takes no pushes".to_string()))
    }
    async fn page(&self, _finished: usize) -> Result<RunnerPage, RunnerError> {
        Ok(RunnerPage {
            owner: OWNER.to_string(),
            recent_runs: self.runs.lock().unwrap().clone(),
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

struct Never;

#[async_trait::async_trait]
impl Integrator for Never {
    async fn integrate(&self, _entry: &MergeEntry) -> RunOutcome {
        std::future::pending().await
    }
}

/// The runner's run number `seq`, as its page names it.
fn run(seq: u64, outcome: RunResult, cause: RunCause) -> RunRecord {
    let started_at = Utc.with_ymd_and_hms(2026, 12, 4, 12, 0, 0).unwrap()
        + chrono::Duration::minutes(i64::try_from(seq).unwrap());
    RunRecord {
        seq,
        by: Some(OWNER.to_string()),
        kind: RunKind::Single,
        round: None,
        entries: Vec::new(),
        base: Some(format!("base{seq}")),
        merge: None,
        created_target: false,
        landed: None,
        landed_entries: 0,
        started_at,
        ended_at: started_at + chrono::Duration::minutes(5),
        took_ms: 300_000,
        steps: Vec::new(),
        outcome,
        cause,
        tests: Vec::new(),
        files: Vec::new(),
        reason: String::new(),
        output: None,
    }
}

fn repo(dir: &std::path::Path) -> RepoPaths {
    RepoPaths::new(dir.to_path_buf(), dir.join(".git"), &dir.join("w"))
}

async fn hub(dir: &std::path::Path) -> MergeQueue {
    MergeQueue::open(repo(dir), Arc::new(Never), Limits::default())
        .await
        .unwrap()
}

fn link(dir: &std::path::Path, hub: &MergeQueue, runner: &Arc<Recorded>) -> RunnerLink {
    let lease = Arc::new(RemoteLease::new(
        dir.to_path_buf(),
        "origin",
        "hub:h1",
        LeaseTimes::default(),
    ));
    RunnerLink::new(
        Arc::clone(runner) as Arc<dyn RunnerApi>,
        hub.clone(),
        lease,
        Arc::new(AtomicBool::new(false)),
    )
}

fn read(runs: &[RunRecord]) -> Vec<(Option<&str>, u64, RunResult)> {
    runs.iter()
        .map(|run| (run.by.as_deref(), run.seq, run.outcome))
        .collect()
}

#[tokio::test]
async fn the_hub_mirrors_its_runners_runs_once_each() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub(dir.path()).await;
    let runner = Arc::new(Recorded::default());
    *runner.runs.lock().unwrap() = vec![
        run(2, RunResult::Failed, RunCause::Entry),
        run(1, RunResult::Landed, RunCause::Clean),
    ];
    let link = link(dir.path(), &hub, &runner);

    link.poll(10).await;
    link.poll(10).await;
    let by = Some(OWNER);
    assert_eq!(
        read(&hub.recent_runs(10).await),
        [(by, 2, RunResult::Failed), (by, 1, RunResult::Landed)],
        "a second poll adds nothing"
    );

    runner
        .runs
        .lock()
        .unwrap()
        .insert(0, run(3, RunResult::Held, RunCause::TargetBroken));
    link.poll(10).await;
    let runs = hub.recent_runs(10).await;
    assert_eq!(read(&runs).len(), 3);
    assert_eq!((runs[0].seq, runs[0].cause), (3, RunCause::TargetBroken));
    assert_eq!(runs[0].base.as_deref(), Some("base3"));

    let reopened = self::hub(dir.path()).await;
    assert_eq!(reopened.recent_runs(10).await, runs, "the copy is on disk");
}

#[tokio::test]
async fn a_failed_run_on_the_runner_keeps_its_output_on_the_hub() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub(dir.path()).await;
    let runner = Arc::new(Recorded::default());
    let output = "error: linking with `cc` failed: exit status: 1\nnote: final link failed";
    let failed = RunRecord {
        reason: "build `bash .aura/queue-check.sh build` ended with exit 1:".to_string(),
        output: Some(output.to_string()),
        ..run(1, RunResult::Failed, RunCause::Entry)
    };
    // The page crosses the wire as JSON, as the node serves it.
    let page = RunnerPage {
        owner: OWNER.to_string(),
        recent_runs: vec![failed],
        ..RunnerPage::default()
    };
    let sent: RunnerPage = serde_json::from_str(&serde_json::to_string(&page).unwrap()).unwrap();
    *runner.runs.lock().unwrap() = sent.recent_runs;

    link(dir.path(), &hub, &runner).poll(10).await;

    let reopened = self::hub(dir.path()).await;
    let runs = reopened.recent_runs(10).await;
    assert_eq!(runs[0].output.as_deref(), Some(output), "{runs:?}");
}

#[tokio::test]
async fn a_runners_own_runs_are_named_by_its_lease_owner_on_the_hub() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub(dir.path()).await;
    let mut unnamed = run(1, RunResult::Landed, RunCause::Clean);
    unnamed.by = None;
    let added = hub.mirror_runs(&[unnamed], OWNER).await.unwrap();
    assert_eq!(added, 1);
    assert_eq!(
        read(&hub.recent_runs(10).await),
        [(Some(OWNER), 1, RunResult::Landed)]
    );
}
