//! A runner's start is bounded: the node starts it under the lock every
//! queue route takes, so a start that hung (a disk that stopped
//! answering) would hang every route, the in-place restart included.

#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(unix)]

use crate::support::*;
use aura_exec_merge_queue::lease::LeaseTimes;
use aura_exec_merge_queue::runner::{QueueRunner, RunnerSpec};
use aura_exec_merge_queue::{QueueError, QUEUE_FILE};
use std::time::Duration;

/// Reload the saved ID rather than deriving a new identity from the clone.
/// No metadata service is needed to reject a local push override.
#[tokio::test]
async fn resumed_runner_refuses_an_unverifiable_push_destination_before_intake() {
    if !has_git() {
        return;
    }
    let world = world();
    let mut spec = super::runner::spec(&world);
    spec.repository_id = Some(42);
    let path = world.root.path().join("saved.json");
    spec.save(&path).await.unwrap();
    let destination = world.root.path().join("wrong.git");
    let run = |args: &[&str]| {
        let output = std::process::Command::new("git")
            .current_dir(&world.hub)
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{:?}", output.stderr);
        output.stdout
    };
    let wrong = destination.to_str().unwrap();
    run(&["init", "--bare", wrong]);
    run(&["remote", "set-url", "--push", "origin", wrong]);
    let saved = RunnerSpec::load(&path).await.unwrap().unwrap();
    let error = QueueRunner::start(saved, None, LeaseTimes::default())
        .await
        .unwrap_err();
    // Refused as an unverified destination, naming the URL that failed.
    assert!(
        matches!(&error, QueueError::UnverifiedDestination(why) if why.contains("push URL")),
        "{error}"
    );
    assert!(run(&["--git-dir", wrong, "for-each-ref"]).is_empty());
}

/// Open `fifo` for writing without blocking, and close it: a reader
/// blocked on it reads its end. Tries for a while, since the reader may
/// still be on its way to it; `false` when none came.
fn release_reader(fifo: &Path) -> bool {
    use rustix::fs::{open, Mode, OFlags};
    for _ in 0..100 {
        if open(fifo, OFlags::WRONLY | OFlags::NONBLOCK, Mode::empty()).is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

#[tokio::test]
async fn a_start_that_hangs_on_its_queue_file_gives_up_in_time() {
    if !has_git() {
        return;
    }
    let world = world();
    let spec = RunnerSpec {
        repository_id: None,
        repo: world.hub.clone(),
        work: world.root.path().join("runner-work"),
        remote: "origin".to_string(),
        owner: "runner:test".to_string(),
        checks: aura_exec_merge_queue::runner::CheckConfinement::Unconfined,
    };
    let queue_dir = RepoPaths::of(&spec.repo)
        .await
        .unwrap()
        .with_work_root(&spec.work)
        .queue_dir();
    std::fs::create_dir_all(&queue_dir).unwrap();
    // A queue file nobody ever writes: reading it never ends.
    let fifo = queue_dir.join(QUEUE_FILE);
    rustix::fs::mknodat(
        rustix::fs::CWD,
        &fifo,
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
        0,
    )
    .unwrap();

    let started =
        QueueRunner::start_within(spec, None, LeaseTimes::default(), Duration::from_secs(3));
    let started = tokio::time::timeout(Duration::from_secs(30), started).await;
    let released = release_reader(&fifo);

    let error = started
        .expect("the start never gave up")
        .expect_err("a start whose queue file hangs can't succeed");
    assert!(
        matches!(error, QueueError::TimedOut { after, .. } if after == Duration::from_secs(3)),
        "{error}"
    );
    assert!(released, "the start had reached its queue file");
}
