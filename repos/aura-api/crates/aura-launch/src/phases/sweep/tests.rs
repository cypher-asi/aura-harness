use super::ABANDONED_MS;
use crate::fake::Call;
use crate::phases::tests::{Fixture, BASE};
use crate::wire::{LaunchState, Phase};

/// A launch started for `agent` that is left after `create`.
async fn abandoned(f: &Fixture, key: &str, agent: char) -> uuid::Uuid {
    let id = f.start_with(&f.request(key, agent)).await.unwrap().id;
    f.provider.state().boot_polls = u32::MAX;
    let view = f.advance(id).await.unwrap();
    assert_eq!(
        (view.phase, view.state),
        (Phase::Boot, LaunchState::Pending)
    );
    id
}

#[tokio::test]
async fn an_abandoned_launch_is_cleaned_by_another_members_start() {
    let f = Fixture::new();
    let left = abandoned(&f, "key-a", 'a').await;
    f.clock.advance_ms(ABANDONED_MS - 1000);
    let other = f.start_with(&f.request("key-b", 'b')).await.unwrap();
    assert_eq!(
        f.launch(left).state,
        LaunchState::Pending,
        "not idle long enough"
    );
    assert_eq!(f.launch(other.id).ordinal, 1);
    f.clock.advance_ms(ABANDONED_MS);
    f.start_with(&f.request("key-c", 'c')).await.ok();
    assert_eq!(f.launch(left).state, LaunchState::Failed, "swept");
    assert!(!f.provider.state().vms.contains_key(BASE));
}

/// With no fixed number of slots, members launch side by side: a launch
/// just started, not yet advanced, is not swept by another member's start
/// until it has been idle for `ABANDONED_MS`.
#[tokio::test]
async fn a_launch_just_started_is_not_swept_by_another_members_start() {
    let f = Fixture::new();
    let first = f.start_with(&f.request("key-a", 'a')).await.unwrap().id;
    let second = f.start_with(&f.request("key-b", 'b')).await.unwrap().id;
    assert_eq!(f.launch(first).state, LaunchState::Running, "not swept");
    assert_eq!(f.launch(second).ordinal, 1);
    assert_eq!(f.run(first).await.state, LaunchState::ReadyServer);
    f.clock.advance_ms(ABANDONED_MS + 1000);
    f.start_with(&f.request("key-c", 'c')).await.unwrap();
    assert_eq!(
        f.launch(second).state,
        LaunchState::Failed,
        "idle, so swept"
    );
}

#[tokio::test]
async fn the_members_own_launch_is_resumed_not_swept() {
    let f = Fixture::new();
    let left = abandoned(&f, "key-a", 'a').await;
    f.clock.advance_ms(2 * ABANDONED_MS);
    let again = f.start_with(&f.request("key-a2", 'a')).await.unwrap();
    assert_eq!(again.id, left);
    assert_eq!(f.launch(left).state, LaunchState::Pending, "not swept");
    // Idle past the boot deadline, it then fails by itself, and cleans.
    let view = f.run(left).await;
    assert_eq!(view.state, LaunchState::Failed);
    assert_eq!(view.failure.unwrap().code, crate::wire::Code::BootTimeout);
    assert_eq!(f.leftovers(), (0, 0));
}

#[tokio::test]
async fn ready_sleeping_and_waking_launches_are_never_swept() {
    let f = Fixture::new();
    let (ready, _) = f.launched().await;
    f.clock.advance_ms(2 * ABANDONED_MS);
    for n in 0..3 {
        f.start_with(&f.request(&format!("key-{n}"), 'b'))
            .await
            .ok();
        f.clock.advance_ms(2 * ABANDONED_MS);
    }
    assert_eq!(f.launch(ready).state, LaunchState::ReadyServer);
    assert!(f.provider.state().vms.contains_key(BASE));
}

/// EXP294's case: a sleeping legacy machine with a reservation and no
/// launch, beside an abandoned launch. Ten sweeps clean the launch and
/// never touch the legacy machine.
#[tokio::test]
async fn ten_sweeps_leave_a_sleeping_legacy_machine_as_it_was() {
    let f = Fixture::new();
    let generation = "e".repeat(64);
    let legacy = format!("{BASE}-2");
    f.store
        .add_legacy(2, &legacy, &generation, Some(&"d".repeat(64)));
    f.provider.add_foreign(&legacy, &generation);
    f.provider.state().vms.get_mut(&legacy).unwrap().status = crate::provider::VmStatus::Stopped;
    let before = f.provider.state().vms[&legacy].clone();
    let left = abandoned(&f, "key-a", 'a').await;
    for n in 0..10 {
        f.clock.advance_ms(2 * ABANDONED_MS);
        f.start_with(&f.request(&format!("key-{n}"), 'b'))
            .await
            .ok();
    }
    assert_eq!(f.launch(left).state, LaunchState::Failed);
    assert_eq!(f.provider.state().vms[&legacy], before);
    assert!(f
        .store
        .contents()
        .rows
        .iter()
        .any(|row| row.generation == generation));
    for (call, what) in &f.provider.state().calls {
        if call.mutates() {
            assert!(
                what != &before.instance && what != &legacy,
                "{call:?} {what}"
            );
        }
    }
    assert!(f.provider.calls_of(Call::Start).is_empty());
}

#[tokio::test]
async fn a_restarted_single_member_recovers_only_an_idle_unpublished_attempt() {
    use crate::phases::tests::refused;
    use crate::wire::{Code, NodeToken};
    let f = Fixture::new();
    let id = abandoned(&f, "lost", 'a').await;
    let mut fresh = f.request("fresh", 'a');
    fresh.node_token_hash = NodeToken::from_bytes([5; 32]).hash();
    assert_eq!(
        refused(f.start_with(&fresh).await).code,
        Code::SlotContended
    );
    assert!(f.provider.calls_of(Call::Destroy).is_empty());
    f.clock.advance_ms(2 * ABANDONED_MS);
    let mut duplicate = fresh.clone();
    duplicate.idempotency_key = "lost".into();
    assert_eq!(
        refused(f.start_with(&duplicate).await).code,
        Code::NodeTokenMismatch
    );
    assert_eq!(f.launch(id).state, LaunchState::Pending);
    let new = f.start_with(&fresh).await.unwrap();
    assert_ne!(new.id, id);
    assert_eq!(f.launch(id).state, LaunchState::Failed);
    assert_eq!(f.launch(new.id).ordinal, 0);
    assert_eq!(f.start_with(&fresh).await.unwrap().id, new.id);
    assert_eq!(f.provider.calls_of(Call::Destroy).len(), 1);
}
