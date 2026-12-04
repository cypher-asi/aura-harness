//! The queue's merge commit is built the same way every time (roadmap
//! 3.4): two runs of one landing make one commit id, a retry after a
//! cut-off run or a lost push reply records the merge already on the
//! target instead of stacking another, and a branch whose tip is a merge
//! the queue made (the q874 and q883 shape) lands the agent's own head.
//!
//! Commits are dated by hand, so a date taken from the clock can't pass
//! for the reproducible one.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use aura_exec_merge_queue::forge::{CheckState, PrState};
use aura_exec_merge_queue::QueueAction;
use support::forge::FakeForge;
use support::*;

const MAIN_DATE: &str = "1700000000 +0000";
const HEAD_DATE: &str = "1700001000 +0000";
const QUEUE_EMAIL: &str = "merge-queue@aura.local";
const BRANCH: &str = "aura/a-rus1";

/// `git <args>` in `dir` as `who <email>`, its commits dated `date`.
fn git_as(dir: &Path, (who, email): (&str, &str), date: &str, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", who)
        .env("GIT_AUTHOR_EMAIL", email)
        .env("GIT_COMMITTER_NAME", who)
        .env("GIT_COMMITTER_EMAIL", email)
        .env("GIT_AUTHOR_DATE", date)
        .env("GIT_COMMITTER_DATE", date)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Commit `file` in `dir`, dated `date`; returns the commit.
fn commit_dated(dir: &Path, file: &str, date: &str) -> String {
    std::fs::write(dir.join(file), file).unwrap();
    git(dir, &["add", "-A"]);
    git_as(dir, ("t", "t@t"), date, &["commit", "-qm", file]);
    git(dir, &["rev-parse", "HEAD"])
}

/// Main moves on by one commit dated `date`; returns its new tip.
fn main_moves(world: &World, file: &str, date: &str) -> String {
    git(&world.agent, &["fetch", "-q", "origin"]);
    git(
        &world.agent,
        &["checkout", "-q", "-B", "main", "origin/main"],
    );
    let tip = commit_dated(&world.agent, file, date);
    git(&world.agent, &["push", "-q", "origin", "main"]);
    tip
}

/// The agent commits `file` on [`BRANCH`] off main, dated [`HEAD_DATE`],
/// and pushes it; the push to queue.
fn agent_pushes_dated(world: &World, file: &str) -> MergeRequest {
    git(&world.agent, &["fetch", "-q", "origin"]);
    git(
        &world.agent,
        &["checkout", "-q", "-B", BRANCH, "origin/main"],
    );
    let head = commit_dated(&world.agent, file, HEAD_DATE);
    git(&world.agent, &["push", "-q", "origin", BRANCH]);
    MergeRequest {
        push: QueuedPush {
            branch: BRANCH.to_string(),
            head,
            remote: Some("origin".to_string()),
        },
        origin: Origin::default(),
    }
}

/// How many commits on origin's main merge [`BRANCH`].
fn merges_of_branch(world: &World) -> usize {
    let subjects = git(&world.origin, &["log", "--format=%s", "main"]);
    let prefix = format!("Merge {BRANCH} ");
    subjects
        .lines()
        .filter(|subject| subject.starts_with(&prefix))
        .count()
}

fn parents(world: &World, commit: &str) -> Vec<String> {
    git(&world.origin, &["rev-list", "--parents", "-n", "1", commit])
        .split_whitespace()
        .skip(1)
        .map(str::to_string)
        .collect()
}

fn on_main(world: &World, commit: &str) -> bool {
    Command::new("git")
        .args(["merge-base", "--is-ancestor", commit, "main"])
        .current_dir(&world.origin)
        .status()
        .unwrap()
        .success()
}

/// The merge the queue tested: the commit it marked passed that isn't
/// the PR's head.
fn tested_merge(forge: &FakeForge, head: &str) -> String {
    let statuses = forge.statuses.lock().unwrap();
    statuses
        .iter()
        .find(|(sha, state, _)| *state == CheckState::Success && sha != head)
        .map(|(sha, _, _)| sha.clone())
        .expect("the queue marked its tested merge passed")
}

#[tokio::test]
async fn two_runs_of_one_landing_build_the_same_merge_commit() {
    if !has_git() {
        return;
    }
    let world = world();
    let main_before = main_moves(&world, "m.txt", MAIN_DATE);
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let (queue, processor) =
        queue_with_forge(&world, QueueConfig::unchecked("main"), Arc::clone(&forge)).await;
    let request = agent_pushes_dated(&world, "a.txt");
    let head = request.push.head.clone();
    queue.enqueue(request).await.unwrap();
    // The first run is cut off after it built and tested its merge: its
    // PR is closed just before it lands.
    let closer = Arc::clone(&forge);
    forge.before_next_merge(move || closer.close(1));

    let first = processor.process_next().await.unwrap().unwrap();
    assert_eq!(first.status, MergeStatus::Failed, "{:?}", first.detail);
    assert_eq!(origin_main(&world), main_before, "nothing landed");
    let first_merge = tested_merge(&forge, &head);

    forge.prs.lock().unwrap()[0].state = PrState::Open;
    queue
        .act(
            QueueAction::Requeue {
                id: first.id.clone(),
            },
            "test",
        )
        .await
        .unwrap()
        .unwrap();
    let second = processor.process_next().await.unwrap().unwrap();

    assert_eq!(second.status, MergeStatus::Merged, "{:?}", second.detail);
    let landed = origin_main(&world);
    assert_eq!(
        landed, first_merge,
        "the second run rebuilt the same commit"
    );
    assert_eq!(second.merged.as_deref(), Some(landed.as_str()));
    assert_eq!(parents(&world, &landed), vec![main_before, head.clone()]);
    let shown = git(
        &world.origin,
        &["log", "-1", "--format=%at %ct %ce", &landed],
    );
    assert_eq!(shown, format!("1700001000 1700001000 {QUEUE_EMAIL}"));
    let message = git(&world.origin, &["log", "-1", "--format=%B", &landed]);
    assert!(
        message.contains(&format!("Aura-Queue-Entry: {} {BRANCH} {head}", first.id)),
        "{message}"
    );
}

#[tokio::test]
async fn a_retry_after_a_cut_off_run_records_its_own_merge_on_main() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let (queue, processor) =
        queue_with_forge(&world, QueueConfig::unchecked("main"), Arc::clone(&forge)).await;
    let request = agent_pushes_dated(&world, "a.txt");
    let head = request.push.head.clone();
    queue.enqueue(request.clone()).await.unwrap();
    let landed = processor.process_next().await.unwrap().unwrap();
    assert_eq!(landed.status, MergeStatus::Merged, "{:?}", landed.detail);
    let merge = origin_main(&world);
    // The run was cut off before it could say so or delete the branch,
    // and main moved on meanwhile.
    git(
        &world.agent,
        &[
            "push",
            "-q",
            "origin",
            &format!("{head}:refs/heads/{BRANCH}"),
        ],
    );
    let moved_on = main_moves(&world, "later.txt", MAIN_DATE);

    let (queue_b, processor_b) = second_queue(&world, Arc::clone(&forge)).await;
    queue_b.enqueue(request).await.unwrap();
    let retried = processor_b.process_next().await.unwrap().unwrap();

    assert_eq!(retried.status, MergeStatus::Merged, "{:?}", retried.detail);
    assert_eq!(
        retried.merged.as_deref(),
        Some(merge.as_str()),
        "its own merge"
    );
    assert_eq!(origin_main(&world), moved_on, "main didn't move");
    assert_eq!(merges_of_branch(&world), 1, "no second merge");
    assert_eq!(forge.tip(BRANCH), None, "the branch went");
}

/// A queue of `world`'s repo on a clone of its own, as a restarted runner
/// on a fresh disk would be.
async fn second_queue(world: &World, forge: Arc<FakeForge>) -> (MergeQueue, Processor) {
    let hub = world.root.path().join("hub2");
    let origin = world.origin.to_str().unwrap();
    git(
        world.root.path(),
        &["clone", "-q", origin, hub.to_str().unwrap()],
    );
    let repo = RepoPaths::of(&hub)
        .await
        .unwrap()
        .with_work_root(&world.root.path().join("work2"));
    let integrator =
        GitIntegrator::new(repo.clone(), QueueConfig::unchecked("main")).with_forge(forge);
    let queue = MergeQueue::open(repo, Arc::new(integrator), Limits::default())
        .await
        .unwrap();
    let processor = queue.processor().await.unwrap().unwrap();
    (queue, processor)
}

#[cfg(unix)]
#[tokio::test]
async fn a_push_whose_reply_was_lost_is_recorded_without_a_second_merge() {
    use std::os::unix::fs::PermissionsExt;
    if !has_git() {
        return;
    }
    let world = world();
    let request = agent_pushes_dated(&world, "a.txt");
    let head = request.push.head.clone();
    // Main moved since the agent branched: the push lands a merge.
    let before = main_moves(&world, "m.txt", MAIN_DATE);
    // Main moves, then the reply takes longer than the queue waits.
    let hook = world.origin.join("hooks").join("post-receive");
    let script = "#!/bin/sh\n\
                  while read old new ref; do\n\
                    if [ \"$ref\" = refs/heads/main ]; then sleep 8; fi\n\
                  done\n\
                  exit 0\n";
    std::fs::write(&hook, script).unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let config = QueueConfig {
        git_timeout: std::time::Duration::from_secs(3),
        ..QueueConfig::unchecked("main")
    };
    let (queue, processor) = queue(&world, config).await;
    queue.enqueue(request).await.unwrap();

    let started = std::time::Instant::now();
    let done = processor.process_next().await.unwrap().unwrap();

    assert!(
        started.elapsed() >= std::time::Duration::from_secs(3),
        "the push's reply was cut off"
    );
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    let main = origin_main(&world);
    assert_eq!(done.merged.as_deref(), Some(main.as_str()));
    assert_eq!(parents(&world, &main), vec![before, head]);
    assert_eq!(merges_of_branch(&world), 1);
}

/// What a queue from before q881 did: merge `head` into `main` as the
/// queue and push that merge onto [`BRANCH`]; returns the merge.
fn queue_merges_onto_branch(world: &World, main: &str, head: &str) -> String {
    let agent = &world.agent;
    git(agent, &["checkout", "-q", "--detach", main]);
    let said = format!("Merge {BRANCH} (q1) through the merge queue");
    let queue_id = ("aura merge queue", QUEUE_EMAIL);
    let args = ["merge", "-q", "--no-ff", "-m", &said, head];
    git_as(agent, queue_id, MAIN_DATE, &args);
    let merge = git(agent, &["rev-parse", "HEAD"]);
    let spec = format!("{merge}:refs/heads/{BRANCH}");
    git(agent, &["push", "-q", "origin", &spec]);
    merge
}

#[tokio::test]
async fn a_queue_merge_on_the_branch_lands_the_agents_own_head_once() {
    if !has_git() {
        return;
    }
    let world = world();
    let forge = Arc::new(FakeForge::new(world.origin.clone()));
    let (queue, processor) =
        queue_with_forge(&world, QueueConfig::unchecked("main"), Arc::clone(&forge)).await;
    let before = origin_main(&world);
    let request = agent_pushes_dated(&world, "a.txt");
    let head = request.push.head.clone();
    // An older queue pushed its tested merge onto the branch (q883).
    let queue_merge = queue_merges_onto_branch(&world, &before, &head);
    queue.enqueue(request).await.unwrap();

    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    let main = origin_main(&world);
    assert_eq!(
        parents(&world, &main),
        vec![before, head],
        "the agent's own head"
    );
    assert!(
        !on_main(&world, &queue_merge),
        "the queue's merge isn't merged again"
    );
    assert_eq!(merges_of_branch(&world), 1);
    let pr = forge.pr_of(BRANCH);
    assert_eq!(pr.state, PrState::Closed);
    let comments = forge.comments_on(pr.number);
    assert!(
        comments
            .iter()
            .any(|said| said.contains("older merge queue")),
        "{comments:?}"
    );
    assert_eq!(forge.tip(BRANCH), None, "the branch went");
}
