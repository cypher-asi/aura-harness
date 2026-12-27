//! The lease's lock and the landing push (roadmap item 5): a renewal
//! made while a landing push is under way answers at once instead of
//! waiting for it (the q824 and q844 hangs), and a queue whose lease
//! was taken while its push was under way still moves nothing.
//!
//! A `pre-receive` hook on the bare origin holds every push to `main`
//! until the test lets it go, standing in for a slow GitHub.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::lease::{clock, landing, lease_on_origin, leased_queue, second_clone, TIMES};
use crate::support;

use aura_exec_merge_queue::lease::{Fenced, Ownership, RemoteLease};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;
use support::*;

/// The hook's markers: it touches `started` when a push to `main`
/// reaches it, and lets that push go once `go` exists (or after a minute,
/// so a failing test never hangs).
struct HeldPushes {
    started: PathBuf,
    go: PathBuf,
}

impl HeldPushes {
    fn install(world: &World) -> Self {
        let started = world.root.path().join("push-started");
        let go = world.root.path().join("push-go");
        let script = format!(
            "#!/bin/sh\n\
             while read old new ref; do\n\
               if [ \"$ref\" = refs/heads/main ]; then\n\
                 touch '{started}'\n\
                 i=0\n\
                 while [ ! -f '{go}' ] && [ $i -lt 600 ]; do sleep 0.1; i=$((i+1)); done\n\
               fi\n\
             done\n\
             exit 0\n",
            started = started.display(),
            go = go.display(),
        );
        let hook = world.origin.join("hooks").join("pre-receive");
        aura_core_types::test_support::write_executable(&hook, &script).unwrap();
        Self { started, go }
    }

    /// Until a push to `main` waits in the hook.
    async fn started(&self) {
        for _ in 0..600 {
            if self.started.exists() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("no push to main reached the remote");
    }

    fn release(&self) {
        std::fs::write(&self.go, "").unwrap();
    }
}

/// `lease`'s fenced push of `commit` to `main`, under way in a task.
fn push_in_background(
    lease: &Arc<RemoteLease>,
    commit: &str,
) -> tokio::task::JoinHandle<Result<Fenced, aura_exec_merge_queue::QueueError>> {
    let (lease, commit) = (Arc::clone(lease), commit.to_string());
    tokio::spawn(async move { lease.push_fenced(&commit, "refs/heads/main").await })
}

#[tokio::test]
async fn a_renewal_never_waits_for_a_landing_push() {
    if !has_git() {
        return;
    }
    let world = world();
    let now = Arc::new(AtomicI64::new(0));
    let lease = Arc::new(
        RemoteLease::new(world.hub.clone(), "origin", "runner:r1", TIMES).with_clock(clock(&now)),
    );
    assert_eq!(lease.claim().await, Ownership::Owned);
    let commit = landing(&world, &world.hub, "aura/a", "a.txt");
    let held = HeldPushes::install(&world);

    let pushing = push_in_background(&lease, &commit);
    held.started().await;
    let renewed = tokio::time::timeout(Duration::from_secs(1), lease.claim())
        .await
        .expect("the renewal waited for the landing push");
    assert_eq!(renewed, Ownership::Owned);

    held.release();
    assert_eq!(pushing.await.unwrap().unwrap(), Fenced::Pushed);
    assert_eq!(origin_main(&world), commit);
    let epoch = lease_on_origin(&world).epoch;
    assert_eq!(lease.claim().await, Ownership::Owned);
    assert_eq!(
        lease_on_origin(&world).epoch,
        epoch,
        "renewed after the push, not taken again"
    );
}

#[tokio::test]
async fn a_transfer_waits_for_an_in_flight_push_and_swaps_its_renewal() {
    assert!(has_git());
    let world = world();
    let old = Arc::new(RemoteLease::new(
        world.hub.clone(),
        "origin",
        "hub:old",
        TIMES,
    ));
    assert_eq!(old.claim().await, Ownership::Owned);
    let commit = landing(&world, &world.hub, "aura/a", "a.txt");
    let held = HeldPushes::install(&world);
    let pushing = push_in_background(&old, &commit);
    held.started().await;
    let transfer = old.transfer_to(1, "runner:next");
    tokio::pin!(transfer);
    let pending = tokio::time::timeout(Duration::from_millis(100), &mut transfer).await;
    held.release();
    assert!(pending.is_err(), "the transfer overtook the landing push");
    assert_eq!(pushing.await.unwrap().unwrap(), Fenced::Pushed);
    let sent = transfer.await.unwrap();
    assert_eq!(sent, lease_on_origin(&world));
    assert_eq!(sent.epoch, 2);
    assert_eq!(origin_main(&world), commit);
}

#[tokio::test]
async fn a_queue_whose_lease_was_taken_during_its_push_moves_nothing() {
    if !has_git() {
        return;
    }
    let world = world();
    let hub_clone = second_clone(&world, "hub2");
    let (runner_clock, hub_clock) = (Arc::new(AtomicI64::new(0)), Arc::new(AtomicI64::new(0)));
    let runner = Arc::new(
        RemoteLease::new(world.hub.clone(), "origin", "runner:r1", TIMES)
            .with_clock(clock(&runner_clock)),
    );
    let hub = RemoteLease::new(hub_clone, "origin", "hub:h1", TIMES).with_clock(clock(&hub_clock));
    assert_eq!(runner.claim().await, Ownership::Owned);
    let before = origin_main(&world);
    let commit = landing(&world, &world.hub, "aura/a", "a.txt");
    let held = HeldPushes::install(&world);

    let pushing = push_in_background(&runner, &commit);
    held.started().await;
    // By the hub's clock the runner's lease ran out, skew and all.
    hub_clock.store(13, Ordering::SeqCst);
    assert_eq!(hub.claim().await, Ownership::Owned);

    held.release();
    assert_eq!(pushing.await.unwrap().unwrap(), Fenced::NotOwner);
    assert_eq!(origin_main(&world), before, "a stale lease moves nothing");
    assert!(!runner.holds().await);
    assert_eq!(lease_on_origin(&world).owner, "hub:h1");
}

/// A `pre-receive` hook on origin that turns down the first push to
/// `main` and lets every later push in: GitHub's bare `[remote rejected]
/// (failed)` on q979's landing (2026-12-04).
fn refuse_the_first_landing(world: &World) {
    let refused = world.root.path().join("refused-once");
    let script = format!(
        "#!/bin/sh\n\
         while read old new ref; do\n\
           if [ \"$ref\" = refs/heads/main ] && [ ! -f '{refused}' ]; then\n\
             touch '{refused}'\n\
             exit 1\n\
           fi\n\
         done\n\
         exit 0\n",
        refused = refused.display(),
    );
    let hook = world.origin.join("hooks").join("pre-receive");
    aura_core_types::test_support::write_executable(&hook, &script).unwrap();
}

#[tokio::test]
async fn a_landing_the_remote_refused_without_a_reason_lands_on_the_retry() {
    if !has_git() {
        return;
    }
    let world = world();
    let offset = Arc::new(AtomicI64::new(0));
    let (queue, processor, _) = leased_queue(&world, &world.hub, "runner:r1", &offset).await;
    queue
        .enqueue(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    refuse_the_first_landing(&world);

    let done = processor.process_next().await.unwrap().unwrap();

    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    assert_eq!(done.merged.as_deref(), Some(origin_main(&world).as_str()));
    assert!(
        world.root.path().join("refused-once").exists(),
        "the first landing push was refused"
    );
    assert_eq!(lease_on_origin(&world).owner, "runner:r1");
}

#[tokio::test]
async fn explicit_takeover_fences_even_a_frozen_clock_landing_in_receive_pack() {
    if !has_git() {
        return;
    }
    let world = world();
    let instant = chrono::Utc::now();
    let old = Arc::new(
        RemoteLease::new(
            world.hub.clone(),
            "origin",
            "hub:old",
            aura_exec_merge_queue::lease::LeaseTimes::default(),
        )
        .with_clock(Arc::new(move || instant)),
    );
    assert_eq!(old.claim().await, Ownership::Owned);
    let new = RemoteLease::new(
        second_clone(&world, "successor"),
        "origin",
        "hub:new",
        aura_exec_merge_queue::lease::LeaseTimes::default(),
    );
    let (reviewed, _) = new.snapshot().await.unwrap().unwrap();
    let (queue, _, _) =
        leased_queue(&world, &world.hub, "hub:new", &Arc::new(AtomicI64::new(0))).await;
    let before = origin_main(&world);
    let commit = landing(&world, &world.hub, "aura/a", "a.txt");
    let held = HeldPushes::install(&world);
    let pushing = push_in_background(&old, &commit);
    held.started().await;
    let taken = queue
        .force_desktop_takeover(&new, &reviewed, "ops", "restart")
        .await;
    held.release();
    taken.unwrap();
    assert_eq!(pushing.await.unwrap().unwrap(), Fenced::NotOwner);
    assert_eq!(origin_main(&world), before);
}
