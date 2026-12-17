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
