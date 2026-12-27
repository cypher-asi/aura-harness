//! Two requests on one launch at once: exactly one runs each phase; the
//! other answers the launch as it stands and calls nothing.

use super::Fixture;
use crate::env::Clock;
use crate::fake::{Call, FakeFault};
use crate::phases::LEASE_MS;
use crate::wire::{LaunchState, Phase};

#[tokio::test]
async fn a_second_advance_waits_for_the_first() {
    let f = Fixture::new();
    let id = f.start().await.unwrap().id;
    f.provider.fail(Call::Create, FakeFault::Stall, 1);
    let first = f.advance(id);
    tokio::pin!(first);
    tokio::select! {
        _ = &mut first => panic!("the first advance stalls in create"),
        () = f.provider.stalled() => {}
    }
    let calls = f.provider.state().calls.len();
    let second = f.advance(id).await.unwrap();
    assert_eq!(
        (second.phase, second.state),
        (Phase::Create, LaunchState::Running)
    );
    assert_eq!(
        f.provider.state().calls.len(),
        calls,
        "the second called nothing"
    );
    // Once the first's lease has run out, the next request takes over and
    // adopts the machine the first made.
    f.clock.advance_ms(LEASE_MS + 1);
    let view = f.run(id).await;
    assert_eq!(view.state, LaunchState::ReadyServer);
    assert_eq!(
        f.provider.calls_of(Call::Create).len(),
        1,
        "never a second create"
    );
    assert_eq!(f.leftovers(), (1, 1));
}

#[tokio::test]
async fn a_request_whose_lease_ran_out_writes_nothing() {
    let f = Fixture::new();
    let id = f.start().await.unwrap().id;
    let launch = f.launch(id);
    let env = f.env();
    let now = f.clock.now_ms();
    let held = env
        .store
        .lease(id, "old", now, now + 10)
        .await
        .unwrap()
        .unwrap();
    f.clock.advance_ms(20);
    assert!(env
        .store
        .lease(id, "new", now + 20, now + LEASE_MS)
        .await
        .unwrap()
        .is_some());
    let mut next = held.clone();
    next.phase = Phase::Boot;
    assert!(!env
        .store
        .swap(launch.phase, "old", now + 20, &next)
        .await
        .unwrap());
    assert_eq!(f.launch(id).phase, Phase::Create);
}

#[tokio::test]
async fn a_stale_sweep_decision_cannot_cancel_resumed_work() {
    use crate::phases::{run::sweep_one, sweep::ABANDONED_MS};
    let f = Fixture::new();
    let id = f.start().await.unwrap().id;
    f.clock.advance_ms(2 * ABANDONED_MS);
    let cutoff = f.clock.now_ms() - ABANDONED_MS;
    assert_eq!(f.env().store.stale(cutoff).await.unwrap()[0].id, id);
    f.provider.state().boot_polls = 1;
    assert_eq!(f.advance(id).await.unwrap().state, LaunchState::Pending);
    assert!(!sweep_one(f.env(), id, "sweeper", cutoff).await.unwrap());
    assert_eq!(f.run(id).await.state, LaunchState::ReadyServer);
    f.clock.advance_ms(2 * ABANDONED_MS);
    assert!(
        !sweep_one(f.env(), id, "sweeper", f.clock.now_ms() - ABANDONED_MS)
            .await
            .unwrap()
    );
    assert!(f.provider.calls_of(Call::Destroy).is_empty());
}

#[tokio::test]
async fn failed_writes_release_the_lease_and_ready_cannot_resurrect_cleanup() {
    let f = Fixture::new();
    let (id, _) = f.launched().await;
    f.store.fail("swap", 1);
    assert!(f.ready(id).await.is_err());
    f.provider.fail(Call::Destroy, FakeFault::Timeout, 1);
    assert_eq!(
        f.cancel(id).await.unwrap().state,
        LaunchState::CleanupPending
    );
    assert_eq!(
        f.ready(id).await.unwrap().state,
        LaunchState::CleanupPending
    );
    assert_eq!(f.cancel(id).await.unwrap().state, LaunchState::Failed);
}

#[tokio::test]
async fn copied_labels_never_authorize_destroying_a_new_instance() {
    let f = Fixture::new();
    let (id, _) = f.launched().await;
    f.provider
        .state()
        .vms
        .get_mut(super::BASE)
        .unwrap()
        .instance = "replacement".into();
    assert_eq!(
        f.cancel(id).await.unwrap().state,
        LaunchState::CleanupPending
    );
    assert!(f.provider.calls_of(Call::Destroy).is_empty());
    assert_eq!(f.leftovers(), (1, 1));
}

#[tokio::test]
async fn a_restarted_worker_never_adopts_or_mutates_a_relabelled_machine() {
    use crate::wire::Code;

    for (call, phase) in [
        (Call::Create, Phase::Create),
        (Call::StartNode, Phase::Node),
        (Call::Claim, Phase::Claim),
        (Call::PinPort, Phase::Secure),
    ] {
        let f = Fixture::new();
        f.provider.fail(call, FakeFault::LostReply, 1);
        let id = f.start().await.unwrap().id;
        let waiting = f.advance(id).await.unwrap();
        assert_eq!(
            (waiting.phase, waiting.state),
            (phase, LaunchState::Pending)
        );
        let from = {
            let mut state = f.provider.state();
            let machine = state.vms.get_mut(super::BASE).unwrap();
            machine.labels.insert("aura.release".into(), "1".repeat(64));
            state.calls.len()
        };
        let blocked = f.advance(id).await.unwrap();
        assert_eq!(blocked.state, LaunchState::CleanupPending, "{phase:?}");
        assert_eq!(blocked.failure.unwrap().code, Code::SlotConflict);
        assert_eq!(f.leftovers(), (1, 1));
        assert!(f.provider.state().calls[from..]
            .iter()
            .all(|(call, _)| !call.mutates()));
    }
}
