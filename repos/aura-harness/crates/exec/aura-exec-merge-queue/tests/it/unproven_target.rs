//! A target is reported broken only on proof: the rerun of the failing
//! tests on it must show one of them failing there. A rerun that fails
//! some other way (other tests, a build error, a silence cut-off) holds
//! nothing; the entry's failure stands, says what the rerun did, and its
//! run record keeps the rerun's output. And the rerun starts from a
//! clean tree: a file the merge's check left untracked doesn't fail the
//! target (r154 and r156, on a main whose changelog was clean).
//!
//! `sh ci/check` stands in for `.aura/queue-check.sh`. On a tree with
//! the entry's `entry.txt` it fails `entry_case`, as libtest prints it.
//! Elsewhere (the plain target) it does what main's `main-does.txt` says.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support::*;

use aura_exec_merge_queue::{QueueEvent, RunCause};
use std::time::Duration;

const CHECK: &str = r#"#!/bin/sh
fail() { echo "test $1 ... FAILED"; echo; echo "failures:"; echo; echo "---- $1 stdout ----"; echo "assertion failed: $2"; echo; echo "failures:"; echo "    $1"; exit 101; }
if [ -f entry.txt ]; then
  [ -f leaves-stray.txt ] && echo stray > stray.md
  fail entry_case "the entry broke it"
fi
[ -f stray.md ] && fail entry_case "a stray file in the tree"
case "$(cat main-does.txt 2>/dev/null)" in
  other) echo "main says other"; fail other_case "main fails another test" ;;
  build) echo "main says build"; echo "error[E0425]: cannot find value"; echo "error: could not compile \`app\`"; exit 101 ;;
  hang) sleep 3 ;;
esac
echo "test result: ok. 3 passed"
"#;

/// Main gets the check and `main-does.txt` saying `does`.
fn main_does(world: &World, does: &str) {
    let agent = &world.agent;
    git(agent, &["checkout", "-q", "-B", "setup", "origin/main"]);
    std::fs::create_dir_all(agent.join("ci")).unwrap();
    std::fs::write(agent.join("ci/check"), CHECK).unwrap();
    std::fs::write(agent.join("main-does.txt"), format!("{does}\n")).unwrap();
    git(agent, &["add", "-A"]);
    git(agent, &["commit", "-qm", "script check"]);
    git(agent, &["push", "-q", "origin", "HEAD:main"]);
    git(agent, &["fetch", "-q", "origin"]);
}

fn config() -> QueueConfig {
    QueueConfig {
        test: Some("sh ci/check".to_string()),
        check_silence: Duration::from_secs(1),
        ..QueueConfig::unchecked("main")
    }
}

/// Run one entry whose branch adds `entry.txt` (and `extra`) on a main
/// that does `does`; its result, whether the queue held, and the queue
/// with its world (whose folder its record is in).
async fn entry_on_main_that(
    does: &str,
    extra: Option<&str>,
) -> (aura_exec_merge_queue::MergeEntry, bool, MergeQueue, World) {
    let world = world();
    main_does(&world, does);
    let (queue, processor) = queue(&world, config()).await;
    let mut events = queue.subscribe();
    let agent = &world.agent;
    git(
        agent,
        &["checkout", "-q", "-B", "aura/e-rus1", "origin/main"],
    );
    if let Some(file) = extra {
        std::fs::write(agent.join(file), "x\n").unwrap();
    }
    let request = agent_pushes(&world, "aura/e-rus1", "entry.txt", "x\n");
    queue.enqueue(request).await.unwrap();
    let done = processor.process_step().await.unwrap().unwrap();
    let done = done.into_iter().next().unwrap();
    let mut held = false;
    while let Ok(event) = events.try_recv() {
        held |= matches!(event, QueueEvent::Held { .. });
    }
    (done, held, queue, world)
}

/// The entry failed `entry_case`, nothing held, and its reason and run
/// record say the rerun on main did `why`, keeping `printed` from it.
async fn assert_unproven(does: &str, why: &str, printed: &str) {
    let (done, held, queue, _world) = entry_on_main_that(does, None).await;
    assert_eq!(done.status, MergeStatus::Failed, "{:?}", done.detail);
    assert!(!held, "main is not called broken");
    let failure = done.failure.unwrap();
    assert_eq!(failure.tests, vec!["entry_case".to_string()]);
    assert!(
        failure.reason.contains("isn't shown broken"),
        "{}",
        failure.reason
    );
    assert!(failure.reason.contains(why), "{}", failure.reason);
    let runs = queue.recent_runs(1).await;
    let run = runs.first().unwrap();
    assert_eq!(run.cause, RunCause::Entry);
    let output = run.output.clone().unwrap_or_default();
    assert!(output.contains("The rerun on main"), "{output}");
    assert!(output.contains(printed), "{output}");
}

#[tokio::test]
async fn a_main_failing_only_other_tests_is_not_called_broken() {
    if !has_git() {
        return;
    }
    assert_unproven("other", "failed other tests: other_case", "main says other").await;
}

#[tokio::test]
async fn a_main_that_fails_to_build_is_not_called_broken() {
    if !has_git() {
        return;
    }
    assert_unproven("build", "failed to build", "could not compile").await;
}

#[tokio::test]
async fn a_rerun_cut_off_on_main_is_not_called_broken() {
    if !has_git() {
        return;
    }
    assert_unproven("hang", "was cut off: check printed nothing", "").await;
}

#[tokio::test]
async fn a_file_the_merge_left_untracked_does_not_fail_main() {
    if !has_git() {
        return;
    }
    let (done, held, _queue, _world) = entry_on_main_that("pass", Some("leaves-stray.txt")).await;
    assert!(!held, "main is clean once the stray file is gone");
    assert_eq!(done.status, MergeStatus::Failed, "{:?}", done.detail);
    let reason = done.failure.unwrap().reason;
    assert!(reason.contains("pass on main"), "{reason}");
}
