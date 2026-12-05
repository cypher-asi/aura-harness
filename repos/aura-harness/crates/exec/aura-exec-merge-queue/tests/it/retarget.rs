//! A queue that follows its repo's target branch: a repo with only
//! `master` lands there, and a queue held on a target that doesn't exist
//! lands on the new one once the project's setting names it, without a
//! restart. A pause made by hand stays through the change.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use aura_exec_merge_queue::{
    describe_target, set_target_setting, QueueAction, TargetFollower, TargetSource,
};
use support::*;

/// The hub's queue for `world`, following the repo's target, the
/// follower, and its processor.
async fn following_queue(world: &World) -> (MergeQueue, Arc<TargetFollower>, Processor) {
    let repo = repo(world).await;
    let build = {
        let repo = repo.clone();
        move |target: &str| GitIntegrator::new(repo.clone(), QueueConfig::unchecked(target))
    };
    let follower = Arc::new(TargetFollower::new(repo.top.clone(), build).await);
    let integrator: Arc<dyn aura_exec_merge_queue::Integrator> = follower.clone();
    let queue = MergeQueue::open(repo, integrator, Limits::default())
        .await
        .unwrap();
    let processor = queue.processor().await.unwrap().unwrap();
    (queue, follower, processor)
}

/// The agent commits `file` on `branch` off `origin/<base>` and pushes it.
fn push_onto(world: &World, base: &str, branch: &str, file: &str) -> MergeRequest {
    let start = format!("origin/{base}");
    git(&world.agent, &["fetch", "-q", "origin"]);
    git(&world.agent, &["checkout", "-q", "-B", branch, &start]);
    let head = commit(&world.agent, file, "x\n");
    git(&world.agent, &["push", "-q", "origin", branch]);
    MergeRequest {
        push: QueuedPush {
            branch: branch.to_string(),
            head,
            remote: Some("origin".to_string()),
        },
        origin: Origin::default(),
    }
}

#[tokio::test]
async fn a_master_only_repo_lands_on_master() {
    if !has_git() {
        return;
    }
    let world = world_on("master");
    let resolved = describe_target(&world.hub).await;
    assert_eq!(resolved.branch, "master");
    assert_eq!(resolved.source, TargetSource::RemoteDefault);
    let (queue, follower, processor) = following_queue(&world).await;
    assert_eq!(follower.target(), "master");
    let request = push_onto(&world, "master", "aura/m", "m.txt");
    let head = request.push.head.clone();
    queue.enqueue(request).await.unwrap();
    let done = processor.process_next().await.unwrap().unwrap();
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    assert_eq!(git(&world.origin, &["rev-parse", "master"]), head);
}

/// `world` (on `master`) with a config naming `main` committed on
/// master: the queue merges into a branch origin lacks.
fn naming_a_missing_main(world: &World) {
    let seed = &world.agent;
    git(seed, &["checkout", "-q", "master"]);
    std::fs::create_dir_all(seed.join(".aura")).unwrap();
    commit(seed, ".aura/merge-queue.toml", "target = \"main\"\n");
    git(seed, &["push", "-q", "origin", "master"]);
    git(&world.hub, &["pull", "-q", "--ff-only"]);
}

#[tokio::test]
async fn a_queue_held_on_a_missing_target_lands_once_the_setting_names_another() {
    if !has_git() {
        return;
    }
    let world = world_on("master");
    naming_a_missing_main(&world);
    let (queue, follower, processor) = following_queue(&world).await;
    assert_eq!(follower.target(), "main");
    let request = push_onto(&world, "master", "aura/stuck", "s.txt");
    let head = request.push.head.clone();
    queue.enqueue(request).await.unwrap();
    let _ = processor.process_next().await.unwrap();
    let page = queue.page(10).await;
    assert!(page.held.is_some(), "held on the missing main: {page:?}");
    assert_eq!(page.entries[0].status, MergeStatus::Queued);
    assert!(processor.process_next().await.unwrap().is_none());
    // Nothing changed: nothing to follow.
    assert_eq!(queue.follow_target().await, None);

    set_target_setting(&world.hub, Some("master"))
        .await
        .unwrap();
    assert_eq!(queue.follow_target().await.as_deref(), Some("master"));
    assert_eq!(follower.target(), "master");
    assert!(queue.page(10).await.held.is_none());
    let done = processor.process_next().await.unwrap().unwrap();
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    assert_eq!(git(&world.origin, &["rev-parse", "master"]), head);
}

#[tokio::test]
async fn a_pause_made_by_hand_stays_through_a_new_target() {
    if !has_git() {
        return;
    }
    let world = world_on("master");
    git(
        &world.agent,
        &["push", "-q", "origin", "origin/master:refs/heads/develop"],
    );
    let (queue, _follower, processor) = following_queue(&world).await;
    let hold = QueueAction::Hold {
        reason: "release freeze".to_string(),
    };
    queue.act(hold, "user").await.unwrap().unwrap();
    set_target_setting(&world.hub, Some("develop"))
        .await
        .unwrap();
    assert_eq!(queue.follow_target().await.as_deref(), Some("develop"));
    queue
        .enqueue(push_onto(&world, "develop", "aura/d", "d.txt"))
        .await
        .unwrap();
    assert!(
        processor.process_next().await.unwrap().is_none(),
        "still paused"
    );
    let held = queue.page(10).await.held.unwrap_or_default();
    assert!(held.contains("release freeze"), "{held}");
    queue
        .act(QueueAction::Resume, "user")
        .await
        .unwrap()
        .unwrap();
    let done = processor.process_next().await.unwrap().unwrap();
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    assert_eq!(
        git(&world.origin, &["rev-parse", "develop"]),
        done.head,
        "landed on the new target"
    );
}
