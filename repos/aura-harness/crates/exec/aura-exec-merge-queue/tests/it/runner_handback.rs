//! Local handback while the runner's provider hangs: the gate opens at
//! once, and the runner's live lease still fences every landing.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::runner_link::{hub, runner_merged, start_runner, Remote};
use crate::support::*;
use aura_exec_merge_queue::lease::Ownership;
use aura_exec_merge_queue::runner::LinkState;
use aura_exec_merge_queue::Integrator;
use std::sync::atomic::{AtomicBool, Ordering};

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
    assert!(
        matches!(hub.integrator.own_landing().await,
        Ownership::HeldBy { owner, .. } if owner == "runner:r1"),
        "live remote lease still fences landing"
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
