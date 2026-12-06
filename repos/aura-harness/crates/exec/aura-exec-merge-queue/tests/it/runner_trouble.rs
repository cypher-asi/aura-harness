//! The runner's trouble holds the queue; the entry's own fault fails it
//! (`docs/merge-queue-reliability.md`, fix 8).
//!
//! Main's `sh ci/check` stands in for a check: it exits 127 (a command
//! not found, as when the config named a script the repos move had
//! moved) always, only while the tree has the entry's `calls-missing.txt`,
//! or only the first time (a mark file outside the tree).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support::*;

use aura_exec_merge_queue::{FailureKind, HoldKind, QueueEvent, RunCause, RunResult};

const CHECK: &str = r#"#!/bin/sh
missing() { echo "sh: 1: scripts/queue-check.sh: not found"; exit 127; }
[ -f always-127.txt ] && missing
[ -f calls-missing.txt ] && missing
if [ -f once.txt ]; then
  mark="$(cat once.txt)"
  if [ ! -f "$mark" ]; then touch "$mark"; missing; fi
fi
echo "build ok"
"#;

fn config() -> QueueConfig {
    QueueConfig {
        build: Some("sh ci/check".to_string()),
        ..QueueConfig::unchecked("main")
    }
}

/// Main gets the check and `extra` files, pushed straight to it.
fn main_with(world: &World, extra: &[(&str, &str)]) {
    let agent = &world.agent;
    git(agent, &["checkout", "-q", "-B", "setup", "origin/main"]);
    std::fs::create_dir_all(agent.join("ci")).unwrap();
    std::fs::write(agent.join("ci/check"), CHECK).unwrap();
    for (file, text) in extra {
        std::fs::write(agent.join(file), text).unwrap();
    }
    git(agent, &["add", "-A"]);
    git(agent, &["commit", "-qm", "the check"]);
    git(agent, &["push", "-q", "origin", "HEAD:main"]);
    git(agent, &["fetch", "-q", "origin"]);
}

/// The holds `events` announced.
fn holds(events: &mut tokio::sync::broadcast::Receiver<QueueEvent>) -> Vec<HoldKind> {
    let mut kinds = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let QueueEvent::Held { hold, .. } = event {
            kinds.push(hold.kind);
        }
    }
    kinds
}

#[tokio::test]
async fn a_check_the_runner_cant_run_holds_the_queue_and_keeps_the_entry() {
    if !has_git() {
        return;
    }
    let world = world();
    main_with(&world, &[("always-127.txt", "x\n")]);
    let (queue, processor) = queue(&world, config()).await;
    let mut events = queue.subscribe();
    let request = agent_pushes(&world, "aura/innocent-rus402", "a.txt", "a\n");
    queue.enqueue(request).await.unwrap();

    let back = processor.process_next().await.unwrap().unwrap();

    assert_eq!(back.status, MergeStatus::Queued, "{:?}", back.detail);
    assert_eq!(back.attempts, 0, "not charged");
    assert!(back.failure.is_none(), "not blamed");
    assert_eq!(holds(&mut events), [HoldKind::Runner]);
    let page = queue.page(10).await;
    let hold = page.hold.expect("the queue holds");
    assert!(hold.reason.contains("exit 127"), "{}", hold.reason);
    assert!(
        hold.excerpt.unwrap_or_default().contains("not found"),
        "what the runner printed"
    );
    let runs = queue.recent_runs(10).await;
    let run = runs.first().expect("the run is recorded");
    assert_eq!(
        (run.outcome, run.cause),
        (RunResult::Held, RunCause::Runner)
    );
}

#[tokio::test]
async fn a_check_only_the_entry_breaks_still_fails_it() {
    if !has_git() {
        return;
    }
    let world = world();
    main_with(&world, &[]);
    let (queue, processor) = queue(&world, config()).await;
    let request = agent_pushes(&world, "aura/breaks-rus402", "calls-missing.txt", "x\n");
    queue.enqueue(request).await.unwrap();

    let failed = processor.process_next().await.unwrap().unwrap();

    assert_eq!(failed.status, MergeStatus::Failed, "{:?}", failed.detail);
    let failure = failed.failure.expect("its report");
    assert_eq!(failure.kind, FailureKind::Check);
    assert!(
        failure.reason.contains("passes on main"),
        "{}",
        failure.reason
    );
    assert!(queue.page(10).await.hold.is_none(), "the queue goes on");
}

#[tokio::test]
async fn a_check_that_passes_on_a_clean_cache_lands_the_entry() {
    if !has_git() {
        return;
    }
    let world = world();
    let mark = world.root.path().join("once.mark");
    main_with(&world, &[("once.txt", &format!("{}\n", mark.display()))]);
    let (queue, processor) = queue(&world, config()).await;
    let request = agent_pushes(&world, "aura/lucky-rus402", "a.txt", "a\n");
    queue.enqueue(request).await.unwrap();

    let merged = processor.process_next().await.unwrap().unwrap();

    assert_eq!(merged.status, MergeStatus::Merged, "{:?}", merged.detail);
    let detail = merged.detail.unwrap_or_default();
    assert!(detail.contains("clean build cache"), "{detail}");
}

#[tokio::test]
async fn a_target_the_remote_lacks_holds_instead_of_failing_the_entry() {
    if !has_git() {
        return;
    }
    let world = world();
    let (queue, processor) = queue(&world, config()).await;
    let request = agent_pushes(&world, "aura/orphan-rus402", "a.txt", "a\n");
    // A branch of its own, so the remote isn't one the queue starts.
    git(&world.origin, &["branch", "develop", "main"]);
    git(&world.origin, &["update-ref", "-d", "refs/heads/main"]);
    queue.enqueue(request).await.unwrap();

    let back = processor.process_next().await.unwrap().unwrap();

    assert_eq!(back.status, MergeStatus::Queued, "{:?}", back.detail);
    let hold = queue.page(10).await.hold.expect("the queue holds");
    assert_eq!(hold.kind, HoldKind::Runner);
    assert!(hold.reason.contains("no branch main"), "{}", hold.reason);
    assert!(hold.reason.contains("other branches"), "{}", hold.reason);
}

#[tokio::test]
async fn a_branch_gone_from_the_remote_still_fails_the_entry() {
    if !has_git() {
        return;
    }
    let world = world();
    let (queue, processor) = queue(&world, config()).await;
    let request = agent_pushes(&world, "aura/gone-rus402", "a.txt", "a\n");
    git(
        &world.origin,
        &["update-ref", "-d", "refs/heads/aura/gone-rus402"],
    );
    queue.enqueue(request).await.unwrap();

    let failed = processor.process_next().await.unwrap().unwrap();

    assert_eq!(failed.status, MergeStatus::Failed, "{:?}", failed.detail);
    let reason = failed.failure.expect("its report").reason;
    assert!(
        reason.contains("aura/gone-rus402 is gone from origin"),
        "{reason}"
    );
    assert!(queue.page(10).await.hold.is_none());
}
