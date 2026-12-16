//! Local handback while the runner's provider hangs: the gate opens at
//! once, and the runner's live lease still fences every landing.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::runner_link::{hub, runner_merged, start_runner, Remote};
use crate::support::*;
use aura_exec_merge_queue::lease::Ownership;
use aura_exec_merge_queue::runner::LinkState;
use aura_exec_merge_queue::Integrator;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(unix)]
fn install_renewal(world: &World, old: &str, renewed: &str) {
    use aura_exec_merge_queue::lease::LEASE_REF;

    // ls-remote advertises the old root but transfers no objects. Before
    // serving the next connection (fetch), renew to an unrelated root:
    // fetching it cannot bring the advertised commit into the hub's clone.
    std::fs::write(
        world.root.path().join("upload-pack"),
        format!(
            "set -eu\n\
             cd ../origin.git\n\
             export GIT_DIR=.\n\
             if test -f renew-next; then\n\
                 git update-ref {LEASE_REF} {renewed} {old}\n\
                 rm renew-next\n\
             elif test \"$(git rev-parse {LEASE_REF})\" = {old}; then\n\
                 touch renew-next\n\
             fi\n\
             exec git upload-pack .\n"
        ),
    )
    .unwrap();
    git(&world.hub, &["config", "protocol.ext.allow", "always"]);
    git(
        &world.hub,
        &["remote", "set-url", "origin", "ext::sh ../upload-pack"],
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_lease_renewed_between_listing_and_fetch_still_fences_landing() {
    use super::lease::TIMES;
    use aura_exec_merge_queue::lease::{LeaseRecord, RemoteLease, LEASE_REF};
    use chrono::DateTime;

    if !has_git() {
        return;
    }
    let world = world();
    let now = DateTime::UNIX_EPOCH;
    let empty = git(&world.origin, &["mktree"]);
    let root = |expires_at| {
        let message = serde_json::to_string(&LeaseRecord {
            owner: "runner:r1".into(),
            epoch: 1,
            expires_at,
        })
        .unwrap();
        git(&world.origin, &["commit-tree", &empty, "-m", &message])
    };
    let old = root(now + TIMES.ttl);
    let until = now + TIMES.ttl + TIMES.ttl;
    let renewed = root(until);
    git(&world.origin, &["update-ref", LEASE_REF, &old]);

    install_renewal(&world, &old, &renewed);
    let hub = RemoteLease::new(world.hub.clone(), "origin", "hub:h1", TIMES)
        .with_clock(Arc::new(move || now));
    let ownership = hub.claim().await;
    assert_eq!(
        git(&world.origin, &["rev-parse", LEASE_REF]),
        renewed,
        "renewal did not run: {ownership:?}"
    );
    // The old read ran `git log` on this missing SHA and returned Unknown.
    let advertised = Command::new("git")
        .current_dir(&world.hub)
        .args(["cat-file", "-e", &old])
        .output()
        .unwrap();
    assert!(
        !advertised.status.success(),
        "old root unexpectedly present"
    );
    assert_eq!(
        ownership,
        Ownership::HeldBy {
            owner: "runner:r1".into(),
            until
        }
    );
}

#[tokio::test]
async fn offline_handback_interrupts_a_hung_poll_without_stealing_a_live_lease() {
    if !has_git() {
        return;
    }
    let world = world();
    let runner = start_runner(&world).await;
    let remote = Arc::new(Remote {
        runner: tokio::sync::RwLock::new(Arc::clone(&runner)),
        down: AtomicBool::new(false),
    });
    let hub = hub(&world, Arc::clone(&remote)).await;
    hub.link
        .forward(agent_pushes(&world, "aura/a", "a.txt", "a\n"))
        .await
        .unwrap();
    runner_merged(&runner, "aura/a").await;
    // Keep the provider call pending after it began, as a broken proxy does.
    let held = remote.runner.write().await;
    let poll = hub.link.poll(10);
    tokio::pin!(poll);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(20), &mut poll)
            .await
            .is_err()
    );
    hub.link.take_local();
    assert!(
        hub.gate.load(Ordering::SeqCst),
        "local eligibility does not wait on release"
    );
    assert_eq!(poll.await.state, LinkState::Stopped);
    let ownership = hub.integrator.own_landing().await;
    assert!(
        matches!(&ownership, Ownership::HeldBy { owner, .. } if owner == "runner:r1"),
        "live remote lease still fences landing: {ownership:?}"
    );
    drop(held);
    assert_eq!(
        hub.link.sync(10).await,
        LinkState::Stopped,
        "a late reply cannot return to cloud"
    );
    runner.stop().await;
    hub.clock.store(60, Ordering::SeqCst);
    assert_eq!(hub.integrator.own_landing().await, Ownership::Owned);
}
