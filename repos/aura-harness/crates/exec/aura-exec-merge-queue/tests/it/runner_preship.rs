//! Pre-ship checks on the runner: a ship pushes its merged commit to a
//! scratch ref, the runner checks it with the target's command in a slot
//! of its own, and the hub's link waits for the verdict, or says the
//! runner can't be asked so the ship checks on its own machine.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::runner_link::{hub, runner_merged, start_runner, Remote};
use crate::support::*;
use aura_exec_merge_queue::runner::{
    PreshipAsk, PreshipJob, PreshipRequest, PreshipState, QueueRunner,
};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// `main` names `test ! -e bad.txt` as its pre-ship check.
fn with_preship(world: &World) {
    git(&world.agent, &["checkout", "-q", "main"]);
    std::fs::create_dir_all(world.agent.join(".aura")).unwrap();
    commit(
        &world.agent,
        ".aura/merge-queue.toml",
        "preship = \"test ! -e bad.txt\"\n",
    );
    git(&world.agent, &["push", "-q", "origin", "main"]);
}

/// The agent commits `file` on `branch` from `main` and pushes the
/// commit to its scratch ref; the request to check it.
fn ship(world: &World, branch: &str, files: &[(&str, &str)]) -> PreshipRequest {
    git(&world.agent, &["fetch", "-q", "origin"]);
    git(
        &world.agent,
        &["checkout", "-q", "-B", branch, "origin/main"],
    );
    let base = git(&world.agent, &["rev-parse", "origin/main"]);
    for (file, text) in files {
        std::fs::write(world.agent.join(file), text).unwrap();
    }
    git(&world.agent, &["add", "-A"]);
    git(&world.agent, &["commit", "-qm", branch]);
    let head = git(&world.agent, &["rev-parse", "HEAD"]);
    let reference = PreshipRequest::scratch_ref(branch);
    git(
        &world.agent,
        &["push", "-q", "origin", &format!("HEAD:{reference}")],
    );
    PreshipRequest {
        branch: branch.to_string(),
        head,
        base,
        reference,
        limit_secs: None,
    }
}

async fn verdict(runner: &QueueRunner, request: PreshipRequest) -> PreshipState {
    let job: PreshipJob = runner.preship_start(request);
    for _ in 0..600 {
        let read = runner.preship_job(&job.id).unwrap();
        if read.state.is_done() {
            return read.state;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the pre-ship job never ended");
}

#[tokio::test]
async fn a_passing_commit_passes_and_a_failing_one_fails() {
    if !has_git() {
        return;
    }
    let world = world();
    with_preship(&world);
    let runner = start_runner(&world).await;

    let good = ship(&world, "aura/good", &[("good.txt", "x")]);
    let state = verdict(&runner, good).await;
    assert!(
        matches!(&state, PreshipState::Passed { command, .. } if command == "test ! -e bad.txt"),
        "{state:?}"
    );

    let bad = ship(&world, "aura/bad", &[("bad.txt", "x")]);
    let state = verdict(&runner, bad).await;
    assert!(matches!(state, PreshipState::Failed { .. }), "{state:?}");
    runner.stop().await;
}

/// The queue's run of `request`'s branch, as the ship pushes it.
fn queued(world: &World, request: &PreshipRequest) -> MergeRequest {
    git(&world.agent, &["push", "-q", "origin", &request.branch]);
    MergeRequest {
        push: QueuedPush {
            branch: request.branch.clone(),
            head: request.head.clone(),
            remote: Some("origin".to_string()),
        },
        origin: Origin::default(),
    }
}

#[tokio::test]
async fn the_queue_lands_code_its_pre_ship_check_passed_without_checking_it_again() {
    if !has_git() {
        return;
    }
    let world = world();
    let ran = world.root.path().join("ran");
    let (build, test) = (
        format!("echo build >> {}", ran.display()),
        format!("echo test >> {}", ran.display()),
    );
    git(&world.agent, &["checkout", "-q", "main"]);
    std::fs::create_dir_all(world.agent.join(".aura")).unwrap();
    let config =
        format!("build = \"{build}\"\ntest = \"{test}\"\npreship = \"{build} && {test}\"\n");
    commit(&world.agent, ".aura/merge-queue.toml", &config);
    git(&world.agent, &["push", "-q", "origin", "main"]);
    let runner = start_runner(&world).await;
    let checks_run = || std::fs::read_to_string(&ran).unwrap_or_default();

    let same = ship(&world, "aura/same", &[("same.txt", "x")]);
    let state = verdict(&runner, same.clone()).await;
    assert!(matches!(state, PreshipState::Passed { .. }), "{state:?}");
    runner.enqueue(queued(&world, &same)).await.unwrap();
    runner_merged(&runner, "aura/same").await;
    assert_eq!(checks_run(), "build\ntest\n", "only the pre-ship check ran");

    // Main moves after the check: the queue's merge is other code.
    let moved = ship(&world, "aura/moved", &[("moved.txt", "x")]);
    let state = verdict(&runner, moved.clone()).await;
    assert!(matches!(state, PreshipState::Passed { .. }), "{state:?}");
    git(&world.agent, &["checkout", "-q", "main"]);
    git(&world.agent, &["pull", "-q", "origin", "main"]);
    commit(&world.agent, "other.txt", "y");
    git(&world.agent, &["push", "-q", "origin", "main"]);
    runner.enqueue(queued(&world, &moved)).await.unwrap();
    runner_merged(&runner, "aura/moved").await;
    assert_eq!(
        checks_run(),
        "build\ntest\nbuild\ntest\nbuild\ntest\n",
        "the queue checked the new merge"
    );
    runner.stop().await;
}

#[tokio::test]
async fn a_branch_cannot_change_the_command_that_checks_it() {
    if !has_git() {
        return;
    }
    let world = world();
    with_preship(&world);
    let runner = start_runner(&world).await;

    let sneaky = ship(
        &world,
        "aura/sneaky",
        &[
            (".aura/merge-queue.toml", "preship = \"true\"\n"),
            ("bad.txt", "x"),
        ],
    );
    let state = verdict(&runner, sneaky).await;
    assert!(matches!(state, PreshipState::Failed { .. }), "{state:?}");
    runner.stop().await;
}

#[tokio::test]
async fn a_target_without_a_check_names_none_and_a_moved_ref_has_no_verdict() {
    if !has_git() {
        return;
    }
    let world = world();
    let runner = start_runner(&world).await;

    let plain = ship(&world, "aura/plain", &[("bad.txt", "x")]);
    assert_eq!(verdict(&runner, plain.clone()).await, PreshipState::NoCheck);

    let moved = PreshipRequest {
        head: "0123456789abcdef0123456789abcdef01234567".to_string(),
        ..plain
    };
    let state = verdict(&runner, moved).await;
    assert!(
        matches!(&state, PreshipState::Unfinished { reason } if reason.contains("moved")),
        "{state:?}"
    );
    runner.stop().await;
}

#[tokio::test]
async fn the_hubs_link_waits_for_the_verdict_or_says_the_runner_cant_be_asked() {
    if !has_git() {
        return;
    }
    let world = world();
    with_preship(&world);
    let runner = start_runner(&world).await;
    let remote = Arc::new(Remote {
        runner: tokio::sync::RwLock::new(Arc::clone(&runner)),
        down: AtomicBool::new(false),
    });
    let hub = hub(&world, Arc::clone(&remote)).await;

    let bad = ship(&world, "aura/bad", &[("bad.txt", "x")]);
    let asked = hub
        .link
        .preship_every(&bad, Duration::from_millis(50), Duration::from_secs(60))
        .await;
    assert!(
        matches!(asked, PreshipAsk::Done(PreshipState::Failed { .. })),
        "{asked:?}"
    );

    remote.down.store(true, std::sync::atomic::Ordering::SeqCst);
    hub.link.sync(10).await;
    let asked = hub
        .link
        .preship_every(&bad, Duration::from_millis(50), Duration::from_secs(60))
        .await;
    assert!(matches!(asked, PreshipAsk::Unavailable(_)), "{asked:?}");
    runner.stop().await;
}
