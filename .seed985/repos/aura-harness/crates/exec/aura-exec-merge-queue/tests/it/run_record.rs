//! The run record on a real repo: a failed batch, the rounds narrowing it
//! down and the run after, each recorded with its commits, steps, outcome
//! and cause; and a run cut off by a restart, recorded when the next
//! processor puts it back.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support::*;

use aura_exec_merge_queue::{
    Integrator, MergeEntry, QueueStore, RunCause, RunKind, RunOutcome, RunRecord, RunResult, Stage,
};

async fn run_all(processor: &Processor) {
    while processor.process_step().await.unwrap().is_some() {}
}

/// Each run as `(kind, round, entries, outcome, cause)`, oldest first.
fn read(runs: &[RunRecord]) -> Vec<(RunKind, Option<u32>, usize, RunResult, RunCause)> {
    runs.iter()
        .rev()
        .map(|run| {
            let entries = run.entries.len();
            (run.kind, run.round, entries, run.outcome, run.cause)
        })
        .collect()
}

/// The runs of a batch of a, bad and c (newest first) name their commits
/// in order from `before`, main's tip before them, to `main` after, and
/// a's run its steps.
fn assert_commits_and_steps(runs: &[RunRecord], before: &str, main: &str) {
    let oldest_first: Vec<&RunRecord> = runs.iter().rev().collect();
    let seqs: Vec<u64> = oldest_first.iter().map(|run| run.seq).collect();
    assert_eq!(seqs, [1, 2, 3, 4]);
    let batch = oldest_first[0];
    assert_eq!(batch.base.as_deref(), Some(before));
    assert!(batch.merge.is_some(), "the batch's tested merge");
    assert!(batch.landed.is_none());
    let a = oldest_first[1];
    assert_eq!(a.entries[0].branch, "aura/a");
    assert_eq!(a.base.as_deref(), Some(before));
    let landed_a = a.landed.clone().unwrap();
    let stages: Vec<Stage> = a.steps.iter().map(|step| step.stage).collect();
    assert_eq!(stages, [Stage::Merge, Stage::Test, Stage::Land], "{a:?}");
    assert!(a.steps.iter().all(|step| step.ended_at.is_some()));
    let bad = oldest_first[2];
    assert_eq!(bad.entries[0].branch, "aura/bad");
    assert_eq!(
        bad.base.as_deref(),
        Some(landed_a.as_str()),
        "on main after a"
    );
    assert!(!bad.reason.is_empty());
    let c = oldest_first[3];
    assert_eq!(c.landed.as_deref(), Some(main));
}

#[tokio::test]
async fn a_failed_batch_its_rounds_and_the_run_after_are_each_recorded() {
    if !has_git() {
        return;
    }
    let world = world();
    let config = QueueConfig {
        test: Some("test ! -f bad.txt".to_string()),
        batch: 4,
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    let before = origin_main(&world);
    for (branch, file) in [
        ("aura/a", "a.txt"),
        ("aura/bad", "bad.txt"),
        ("aura/c", "c.txt"),
    ] {
        let push = agent_pushes(&world, branch, file, "x\n");
        queue.enqueue(push).await.unwrap();
    }

    run_all(&processor).await;

    let runs = queue.recent_runs(10).await;
    use RunCause as C;
    use RunResult as R;
    assert_eq!(
        read(&runs),
        [
            (RunKind::Batch, None, 3, R::Split, C::Batch),
            (RunKind::Single, Some(1), 1, R::Landed, C::Clean),
            (RunKind::Single, Some(2), 1, R::Failed, C::Entry),
            (RunKind::Single, None, 1, R::Landed, C::Clean),
        ]
    );
    assert_commits_and_steps(&runs, &before, &origin_main(&world));
    assert!(runs.iter().all(|run| run.ended_at >= run.started_at));

    let reopened = MergeQueue::open(queue.repo().clone(), Arc::new(Lands), Limits::default())
        .await
        .unwrap();
    assert_eq!(reopened.recent_runs(10).await, runs, "the record survives");
}

#[tokio::test]
async fn a_failed_builds_record_keeps_the_end_of_its_output() {
    if !has_git() {
        return;
    }
    let world = world();
    let build = "if [ -f bad.txt ]; then seq 1 100; echo 'error: linking with `cc` failed'; \
                 echo 'note: final link failed'; exit 1; fi";
    let config = QueueConfig {
        build: Some(build.to_string()),
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    let push = agent_pushes(&world, "aura/bad", "bad.txt", "x\n");
    queue.enqueue(push).await.unwrap();

    run_all(&processor).await;

    let runs = queue.recent_runs(10).await;
    let run = &runs[0];
    assert_eq!(
        (run.outcome, run.cause),
        (RunResult::Failed, RunCause::Entry)
    );
    assert!(run.reason.starts_with("build `"), "{}", run.reason);
    let output = run.output.as_deref().unwrap_or_default();
    assert!(
        output.contains("error: linking with `cc` failed"),
        "{output}"
    );
    assert!(output.ends_with("note: final link failed"), "{output}");
    assert!(!output.contains("\n50\n"), "only the end is kept: {output}");
    assert!(output.lines().count() <= 30, "{output}");
}

/// Lands whatever it is given.
struct Lands;

#[async_trait::async_trait]
impl Integrator for Lands {
    async fn integrate(&self, entry: &MergeEntry) -> RunOutcome {
        RunOutcome::Merged {
            merged: format!("m-{}", entry.branch),
            note: "landed".to_string(),
            pr: None,
        }
    }
}

fn request(branch: &str) -> MergeRequest {
    MergeRequest {
        push: QueuedPush {
            branch: branch.to_string(),
            head: format!("{branch}1"),
            remote: None,
        },
        origin: Origin::default(),
    }
}

#[tokio::test]
async fn a_run_left_running_is_recorded_as_cut_off_by_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let repo = RepoPaths::new(
        dir.path().to_path_buf(),
        dir.path().join(".git"),
        &dir.path().join("w"),
    );
    let queue = MergeQueue::open(repo.clone(), Arc::new(Lands), Limits::default())
        .await
        .unwrap();
    queue.enqueue(request("aura/a")).await.unwrap();
    // A process claimed it and died before it saved the run's end.
    let store = QueueStore::new(repo.queue_dir());
    let (mut state, _) = store.load().unwrap();
    state.claim_next(chrono::Utc::now()).unwrap();
    store.save(&state).unwrap();

    let processor = queue.processor().await.unwrap().unwrap();
    processor.recover().await.unwrap();

    let runs = queue.recent_runs(10).await;
    assert_eq!(
        read(&runs),
        [(
            RunKind::Single,
            None,
            1,
            RunResult::Interrupted,
            RunCause::Restart
        )]
    );
    assert_eq!(runs[0].entries[0].branch, "aura/a");
    assert!(runs[0].reason.contains("restart"), "{}", runs[0].reason);
    processor.recover().await.unwrap();
    assert_eq!(queue.recent_runs(10).await.len(), 1, "recorded once");
}
