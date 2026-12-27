use crate::fake::Call;
use crate::phases::boot::BOOT_DEADLINE_SECS;
use crate::phases::tests::{Fixture, BASE};
use crate::wire::{Code, LaunchState, Next, Phase};

#[tokio::test]
async fn a_slow_boot_answers_pending_until_the_machine_runs() {
    let f = Fixture::new();
    f.provider.state().boot_polls = 3;
    let id = f.start().await.unwrap().id;
    let mut pending = 0;
    loop {
        let view = f.advance(id).await.unwrap();
        if view.state != LaunchState::Pending {
            assert_eq!(view.state, LaunchState::ReadyServer);
            break;
        }
        assert_eq!((view.phase, view.retry_after), (Phase::Boot, Some(2)));
        pending += 1;
        f.clock.advance_secs(2);
    }
    assert_eq!(pending, 3);
}

#[tokio::test]
async fn a_boot_past_its_deadline_times_out_and_cleans_up() {
    let f = Fixture::new();
    f.provider.state().boot_polls = u32::MAX;
    let id = f.start().await.unwrap().id;
    let view = f.advance(id).await.unwrap();
    assert_eq!(view.state, LaunchState::Pending);
    f.clock.advance_secs(BOOT_DEADLINE_SECS + 1);
    let view = f.run(id).await;
    assert_eq!(view.state, LaunchState::Failed);
    let failure = f.failure(id);
    assert_eq!(
        (&failure.code, failure.next),
        (&Code::BootTimeout, Next::Retry)
    );
    assert!(
        failure.message.contains("5 minutes; it was last starting"),
        "{}",
        failure.message
    );
    assert_eq!(f.leftovers(), (0, 0));
}

#[tokio::test]
async fn a_machine_replaced_under_the_name_is_a_conflict() {
    let f = Fixture::new();
    f.provider.state().boot_polls = 1;
    let id = f.start().await.unwrap().id;
    assert_eq!(f.advance(id).await.unwrap().state, LaunchState::Pending);
    let ours = f.launch(id).instance.unwrap();
    f.provider.state().vms.remove(BASE);
    f.provider.add_foreign(BASE, &"f".repeat(64));
    let view = f.run(id).await;
    assert_eq!(view.state, LaunchState::Failed);
    assert_eq!(f.failure(id).code, Code::SlotConflict);
    assert_eq!(f.failure(id).phase, Phase::Boot);
    assert!(
        f.provider.calls_of(Call::Destroy).is_empty(),
        "not ours: {ours}"
    );
}

#[tokio::test]
async fn a_spend_grant_must_still_authorize_create_but_can_expire_during_boot() {
    let mut f = Fixture::new();
    let id = f.start().await.unwrap().id;
    f.caller.fresh = false;
    let failure = crate::phases::tests::refused(f.advance(id).await);
    assert_eq!(failure.code, Code::SignInRequired);
    assert!(f.provider.calls_of(Call::Create).is_empty());

    f.caller.fresh = true;
    f.provider.state().boot_polls = 1;
    assert_eq!(f.advance(id).await.unwrap().phase, Phase::Boot);
    f.caller.fresh = false;
    f.caller.access = crate::phases::Access::Unavailable;
    assert_eq!(f.run(id).await.state, LaunchState::ReadyServer);
    assert_eq!(f.provider.calls_of(Call::Create).len(), 1);
}
