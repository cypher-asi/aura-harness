//! The queue runner on a bare origin, as the cloud machine runs it: it
//! lands an entry at exactly the commit it tested, keeps its build cache
//! warm across entries and restarts, and puts back uncharged an entry a
//! planned stop cut off.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use aura_exec_merge_queue::lease::LeaseTimes;
use aura_exec_merge_queue::runner::{QueueRunner, RunnerSpec};
use std::time::Duration;
use support::*;

/// Main gets a queue config whose test is `test`.
pub(crate) fn main_tests_with(world: &World, test: &str) {
    let agent = &world.agent;
    git(agent, &["checkout", "-q", "-B", "setup", "origin/main"]);
    std::fs::create_dir_all(agent.join(".aura")).unwrap();
    commit(
        agent,
        ".aura/merge-queue.toml",
        &format!("test = '{test}'\n"),
    );
    git(agent, &["push", "-q", "origin", "setup:main"]);
}

pub(crate) fn spec(world: &World) -> RunnerSpec {
    RunnerSpec {
        repository_id: None,
        repo: world.hub.clone(),
        work: world.root.path().join("runner-work"),
        remote: "origin".to_string(),
        owner: "runner:test".to_string(),
        checks: aura_exec_merge_queue::runner::CheckConfinement::Unconfined,
    }
}

pub(crate) async fn start(world: &World) -> QueueRunner {
    QueueRunner::start(spec(world), None, LeaseTimes::default())
        .await
        .unwrap()
}

/// Wait until `branch`'s entry is `status`; panics after a minute.
pub(crate) async fn wait_for(runner: &QueueRunner, branch: &str, status: MergeStatus) -> u32 {
    for _ in 0..1200 {
        let page = runner.page(100).await;
        let found = page
            .entries
            .iter()
            .rev()
            .find(|entry| entry.branch == branch && entry.status == status);
        if let Some(entry) = found {
            return entry.attempts;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{branch} never got to {status:?}");
}

fn log_lines(world: &World, name: &str) -> Vec<String> {
    std::fs::read_to_string(world.root.path().join(name))
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

#[tokio::test]
async fn the_runner_lands_an_entry_exactly_at_the_commit_it_tested() {
    if !has_git() {
        return;
    }
    let world = world();
    git(
        &world.origin,
        &["config", "core.logAllRefUpdates", "always"],
    );
    let log = world.root.path().join("tested.log");
    main_tests_with(
        &world,
        &format!("git rev-parse HEAD >> \"{}\"", log.display()),
    );
    let before = origin_main(&world);
    let runner = start(&world).await;

    let answer = runner
        .enqueue(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    assert_eq!(answer.kind, "added");
    wait_for(&runner, "aura/a", MergeStatus::Merged).await;
    runner.stop().await;

    let main = origin_main(&world);
    assert_eq!(log_lines(&world, "tested.log"), std::slice::from_ref(&main));
    let moves = git(&world.origin, &["reflog", "show", "--format=%H", "main"]);
    let moved: Vec<&str> = moves.lines().take_while(|sha| *sha != before).collect();
    assert_eq!(
        moved,
        [main.as_str()],
        "main moved once, to the tested commit"
    );
    let page = runner.page(10).await;
    assert_eq!(page.owner, "runner:test");
}

#[tokio::test]
async fn the_build_cache_stays_warm_across_entries_and_restarts() {
    if !has_git() {
        return;
    }
    let world = world();
    let log = world.root.path().join("cache.log");
    let test = format!(
        "if [ -f \"$CARGO_TARGET_DIR/built\" ]; then echo warm; else echo cold; \
         touch \"$CARGO_TARGET_DIR/built\"; fi >> \"{}\"",
        log.display()
    );
    main_tests_with(&world, &test);
    let runner = start(&world).await;
    for (branch, file) in [("aura/a", "a.txt"), ("aura/b", "b.txt")] {
        runner
            .enqueue(agent_pushes(&world, branch, file, "x\n"))
            .await
            .unwrap();
        wait_for(&runner, branch, MergeStatus::Merged).await;
    }
    let cache = runner.cache();
    runner.stop().await;
    // A runner started again, as after a restart, finds it warm too.
    let runner = start(&world).await;
    runner
        .enqueue(agent_pushes(&world, "aura/c", "c.txt", "x\n"))
        .await
        .unwrap();
    wait_for(&runner, "aura/c", MergeStatus::Merged).await;
    runner.stop().await;

    assert_eq!(log_lines(&world, "cache.log"), ["cold", "warm", "warm"]);
    assert!(cache.join("built").exists());
    assert!(cache.starts_with(world.root.path().join("runner-work")));
}

#[tokio::test]
async fn planned_stops_mid_check_cost_no_attempt_and_the_entry_lands_once() {
    if !has_git() {
        return;
    }
    let world = world();
    git(
        &world.origin,
        &["config", "core.logAllRefUpdates", "always"],
    );
    let go = world.root.path().join("go");
    main_tests_with(
        &world,
        &format!("while [ ! -f \"{}\" ]; do sleep 0.05; done", go.display()),
    );
    let before = origin_main(&world);
    let mut runner = start(&world).await;
    runner
        .enqueue(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    // Three restarts mid-check, as recycles and app restarts make them.
    for _ in 0..3 {
        wait_for(&runner, "aura/a", MergeStatus::Running).await;
        runner.stop().await;
        let attempts = wait_for(&runner, "aura/a", MergeStatus::Queued).await;
        assert_eq!(attempts, 0, "a planned stop costs no attempt");
        assert_eq!(origin_main(&world), before);
        runner = start(&world).await;
    }
    std::fs::write(&go, "").unwrap();
    let attempts = wait_for(&runner, "aura/a", MergeStatus::Merged).await;
    runner.stop().await;

    assert_eq!(attempts, 1, "only the run that landed counts");
    let moves = git(&world.origin, &["reflog", "show", "--format=%H", "main"]);
    assert_eq!(moves.lines().take_while(|sha| *sha != before).count(), 1);
}

#[tokio::test]
async fn a_stop_for_trouble_mid_check_costs_one_attempt() {
    if !has_git() {
        return;
    }
    let world = world();
    let go = world.root.path().join("go");
    main_tests_with(
        &world,
        &format!("while [ ! -f \"{}\" ]; do sleep 0.05; done", go.display()),
    );
    let runner = start(&world).await;
    runner
        .enqueue(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    wait_for(&runner, "aura/a", MergeStatus::Running).await;
    runner
        .stop_for_trouble("restarted by the machine watchdog")
        .await;
    let attempts = wait_for(&runner, "aura/a", MergeStatus::Queued).await;
    assert_eq!(attempts, 1, "a stop for trouble costs one attempt");

    let runner = start(&world).await;
    std::fs::write(&go, "").unwrap();
    let attempts = wait_for(&runner, "aura/a", MergeStatus::Merged).await;
    runner.stop().await;
    assert_eq!(attempts, 2, "the watchdog's stop and the landing");
}

#[tokio::test]
async fn the_cache_sits_next_to_the_worktree_where_queue_check_keeps_it() {
    if !has_git() {
        return;
    }
    let world = world();
    let runner = start(&world).await;
    let repo = RepoPaths::of(&world.hub)
        .await
        .unwrap()
        .with_work_root(&world.root.path().join("runner-work"));
    runner.stop().await;
    // `.aura/queue-check.sh` honours a CARGO_TARGET_DIR inside the
    // worktree's parent, and replaces any other.
    assert_eq!(runner.cache().parent(), repo.worktree().parent());
}

#[tokio::test]
async fn a_restart_replaces_a_runner_stuck_on_a_run_that_landed() {
    if !has_git() {
        return;
    }
    let world = world();
    git(
        &world.origin,
        &["config", "core.logAllRefUpdates", "always"],
    );
    let never = world.root.path().join("never");
    let finished = world.root.path().join("finished.log");
    main_tests_with(
        &world,
        &format!(
            "while [ ! -f \"{}\" ]; do sleep 0.05; done; echo done >> \"{}\"",
            never.display(),
            finished.display()
        ),
    );
    let runner = start(&world).await;
    runner
        .enqueue(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    wait_for(&runner, "aura/a", MergeStatus::Running).await;
    // The run's landing reached main, but the runner never saw it end:
    // it still shows the entry running, as q824's did.
    let before = origin_main(&world);
    git(&world.agent, &["push", "-q", "origin", "aura/a:main"]);
    let landed = origin_main(&world);

    let runner = runner.restart().await.unwrap();
    wait_for(&runner, "aura/a", MergeStatus::Merged).await;
    runner.stop().await;

    assert!(
        log_lines(&world, "finished.log").is_empty(),
        "the stuck check never ended"
    );
    assert_eq!(origin_main(&world), landed, "nothing landed twice");
    let moves = git(&world.origin, &["reflog", "show", "--format=%H", "main"]);
    assert_eq!(moves.lines().take_while(|sha| *sha != before).count(), 1);
    assert_eq!(runner.page(0).await.owner, "runner:test");
}
