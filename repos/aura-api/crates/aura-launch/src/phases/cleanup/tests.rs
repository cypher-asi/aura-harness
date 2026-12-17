use crate::fake::{Call, FakeFault};
use crate::phases::tests::{Fixture, BASE};
use crate::wire::messages::ProviderStatus;
use crate::wire::{CleanupState, Code, LaunchState, PlanAccess};

/// A launch that fails at `node`, with `fail` set before it runs.
async fn failing(fail: impl FnOnce(&Fixture)) -> (Fixture, uuid::Uuid) {
    let mut f = Fixture::new();
    f.plan = Some(PlanAccess::Claude {
        access_token: "plan-access".into(),
    });
    f.node.script().start_exit = 1;
    fail(&f);
    let id = f.start().await.unwrap().id;
    (f, id)
}

#[tokio::test]
async fn each_step_failing_alone_leaves_what_remains_and_the_next_run_finishes() {
    let table = [
        (Call::RemovePlan, "plan secret not yet removed"),
        (Call::Destroy, "still exists"),
    ];
    for (call, remains) in table {
        let (f, id) = failing(|f| {
            f.provider
                .fail(call, FakeFault::Error(ProviderStatus::Internal), 1);
        })
        .await;
        let view = f.advance(id).await.unwrap();
        assert_eq!(view.state, LaunchState::CleanupPending, "{call:?}");
        let CleanupState::Pending { remaining } = &view.cleanup else {
            panic!("{call:?}: {:?}", view.cleanup)
        };
        assert!(
            remaining.iter().any(|r| r.contains(remains)),
            "{remaining:?}"
        );
        assert_eq!(view.failure.as_ref().unwrap().code, Code::NodeStartFailed);
        assert_eq!(
            view.retry_after,
            Some(crate::phases::cleanup::RETRY_CLEANUP_SECS)
        );
        let view = f.run(id).await;
        assert_eq!(view.state, LaunchState::Failed);
        assert_eq!(f.leftovers(), (0, 0));
    }
}

#[tokio::test]
async fn a_release_that_fails_is_retried() {
    let (f, id) = failing(|f| f.store.fail("release_reservation", 1)).await;
    let view = f.advance(id).await.unwrap();
    let CleanupState::Pending { remaining } = &view.cleanup else {
        panic!("{:?}", view.cleanup)
    };
    assert_eq!(remaining, &vec!["reservation not yet released".to_owned()]);
    assert_eq!(f.run(id).await.state, LaunchState::Failed);
    assert_eq!(f.leftovers(), (0, 0));
}

#[tokio::test]
async fn an_absent_machine_is_already_cleaned() {
    let (f, id) = failing(|_| {}).await;
    // The machine vanished before cleanup: nothing to destroy.
    f.provider.fail(
        Call::Destroy,
        FakeFault::Error(ProviderStatus::Internal),
        100,
    );
    let first = f.advance(id).await.unwrap();
    assert_eq!(first.state, LaunchState::CleanupPending);
    f.provider.state().vms.clear();
    assert_eq!(f.run(id).await.state, LaunchState::Failed);
}

#[tokio::test]
async fn a_machine_without_this_generation_is_never_destroyed() {
    let (f, id) = failing(|_| {}).await;
    f.provider
        .fail(Call::Destroy, FakeFault::Error(ProviderStatus::Internal), 1);
    let first = f.advance(id).await.unwrap();
    assert_eq!(first.state, LaunchState::CleanupPending);
    // Ours went, and a namesake of another generation took the name.
    f.provider.state().vms.clear();
    f.provider.add_foreign(BASE, &"f".repeat(64));
    let destroys = f.provider.calls_of(Call::Destroy).len();
    assert_eq!(f.run(id).await.state, LaunchState::Failed);
    assert_eq!(f.provider.calls_of(Call::Destroy).len(), destroys);
    assert!(f.provider.state().vms.contains_key(BASE));
}
