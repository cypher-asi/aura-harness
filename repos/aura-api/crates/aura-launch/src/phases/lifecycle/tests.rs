use crate::fake::{Call, FakeFault};
use crate::phases::tests::{Fixture, BASE};
use crate::phases::{sleep, wake, Failed};
use crate::provider::VmStatus;
use crate::wire::messages::ProviderStatus;
use crate::wire::{Code, LaunchState, LifecycleRequest, Phase};
use uuid::Uuid;

const REQUEST: LifecycleRequest = LifecycleRequest { protocol: 1 };

/// A launch that reached `ready`.
async fn ready(f: &Fixture) -> Uuid {
    let (id, _) = f.launched().await;
    assert_eq!(f.ready(id).await.unwrap().state, LaunchState::Ready);
    id
}

fn status(f: &Fixture) -> VmStatus {
    f.provider.state().vms[BASE].status
}

#[tokio::test]
async fn a_ready_machine_sleeps_and_wakes_to_ready() {
    let f = Fixture::new();
    let id = ready(&f).await;
    let slept = sleep(f.env(), id, &REQUEST, &f.owner()).await.unwrap();
    assert_eq!(
        (slept.phase, slept.state),
        (Phase::Sleep, LaunchState::Sleeping)
    );
    assert_eq!(status(&f), VmStatus::Stopped);
    f.provider.state().boot_polls = 2;
    let woken = wake(f.env(), id, &REQUEST, &f.owner()).await.unwrap();
    assert_eq!(
        (woken.phase, woken.state, woken.retry_after),
        (Phase::Wake, LaunchState::Pending, Some(2))
    );
    let view = f.run(id).await;
    assert_eq!((view.phase, view.state), (Phase::Wake, LaunchState::Ready));
    assert_eq!(status(&f), VmStatus::Running);
    assert_eq!(
        f.provider.calls_of(Call::Create).len(),
        1,
        "never made again"
    );
}

#[tokio::test]
async fn a_failed_wake_keeps_the_machine_asleep() {
    let f = Fixture::new();
    let id = ready(&f).await;
    sleep(f.env(), id, &REQUEST, &f.owner()).await.unwrap();
    f.provider
        .fail(Call::Start, FakeFault::Error(ProviderStatus::Internal), 1);
    let Err(Failed::Launch(failure)) = wake(f.env(), id, &REQUEST, &f.owner()).await else {
        panic!("expected a refusal")
    };
    assert_eq!(
        (failure.phase, &failure.code),
        (Phase::Wake, &Code::ProviderRefused)
    );
    assert_eq!(f.launch(id).state, LaunchState::Sleeping);
    // A wake whose node never answers times out, and is still kept.
    f.provider.state().boot_polls = u32::MAX;
    wake(f.env(), id, &REQUEST, &f.owner()).await.unwrap();
    f.clock
        .advance_secs(crate::phases::lifecycle::WAKE_DEADLINE_SECS + 1);
    let view = f.run(id).await;
    assert_eq!(view.state, LaunchState::Sleeping);
    assert_eq!(view.failure.unwrap().code, Code::NodeUnreachable);
    assert!(
        f.provider.calls_of(Call::Destroy).is_empty(),
        "never destroyed"
    );
    assert_eq!(f.leftovers(), (1, 1));
}

#[tokio::test]
async fn a_machine_that_is_not_the_launchs_is_left_alone() {
    let f = Fixture::new();
    let id = ready(&f).await;
    f.provider.state().vms.remove(BASE);
    f.provider.add_foreign(BASE, &"f".repeat(64));
    let Err(Failed::Launch(failure)) = sleep(f.env(), id, &REQUEST, &f.owner()).await else {
        panic!("expected a refusal")
    };
    assert_eq!(failure.code, Code::SlotConflict);
    assert!(f.provider.calls_of(Call::Hibernate).is_empty());
}

/// The old path destroyed the machine and released its reservation: the
/// member's next start closes the stale launch and makes a new one.
#[tokio::test]
async fn a_launch_whose_reservation_is_gone_is_closed_by_the_next_start() {
    let f = Fixture::new();
    let id = ready(&f).await;
    let generation = f.launch(id).generation;
    f.provider.state().vms.clear();
    f.store
        .contents()
        .rows
        .retain(|row| row.generation != generation);
    let again = f.start_with(&f.request("key-2", 'a')).await.unwrap();
    assert_ne!(again.id, id);
    assert_eq!(f.launch(id).state, LaunchState::Failed);
    assert_eq!(f.run(again.id).await.state, LaunchState::ReadyServer);
}
