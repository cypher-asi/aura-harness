use crate::fake::{Call, FakeFault};
use crate::phases::tests::{Fixture, BASE};
use crate::wire::messages::ProviderStatus;
use crate::wire::{CleanupState, Code, LaunchState, PlanAccess};

/// A launch that fails at `node` unless `fail` selects a later failure.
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
            // Get past Plans so cleanup really does have a secret to revoke.
            f.node.script().start_exit = 0;
            f.node.script().answer = Some(None);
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
        assert_eq!(view.failure.as_ref().unwrap().code, Code::ClaimRejected);
        assert_eq!(
            view.retry_after,
            Some(crate::phases::cleanup::RETRY_CLEANUP_SECS)
        );
        let view = f.run(id).await;
        assert_eq!(view.state, LaunchState::Failed);
        assert_eq!(f.leftovers(), (0, 0));
        assert!(f.provider.state().plan_secrets.is_empty());
    }
}

#[tokio::test]
async fn node_exit_three_never_waits_on_a_plan_that_was_not_installed() {
    let (f, id) = failing(|f| {
        f.node.script().start_exit = 3;
        f.provider.fail(Call::RemovePlan, FakeFault::Timeout, 100);
    })
    .await;
    let view = f.advance(id).await.unwrap();
    assert_eq!(view.state, LaunchState::Failed);
    assert_eq!(view.cleanup, CleanupState::Done);
    assert_eq!(view.failure.unwrap().code, Code::NodeStartFailed);
    assert!(f.provider.calls_of(Call::AttachPlan).is_empty());
    assert!(f.provider.calls_of(Call::RemovePlan).is_empty());
    assert_eq!(f.leftovers(), (0, 0));
}

#[tokio::test]
async fn a_lost_plan_attachment_reply_still_requires_revocation() {
    let (f, id) = failing(|f| {
        f.node.script().start_exit = 0;
        f.provider.fail(Call::AttachPlan, FakeFault::LostReply, 1);
    })
    .await;
    assert_eq!(f.advance(id).await.unwrap().state, LaunchState::Pending);
    assert!(f.launch(id).body.plan_templates.is_empty());
    assert_eq!(f.provider.state().plan_secrets.len(), 1);
    assert_eq!(f.cancel(id).await.unwrap().state, LaunchState::Failed);
    assert_eq!(f.provider.calls_of(Call::RemovePlan).len(), 1);
    assert!(f.provider.state().plan_secrets.is_empty());
}

#[tokio::test]
async fn fresh_start_can_finish_old_pending_cleanup_but_must_respect_its_lease() {
    use crate::env::Clock;
    use crate::phases::tests::refused;
    use crate::wire::NodeToken;
    let (f, id) = failing(|f| {
        f.provider.fail(Call::Destroy, FakeFault::Timeout, 1);
        f.provider.fail(Call::RemovePlan, FakeFault::Timeout, 100);
    })
    .await;
    assert_eq!(
        f.advance(id).await.unwrap().state,
        LaunchState::CleanupPending
    );
    // An older server recorded the plan choice, then tried to remove a
    // secret even though the node had failed before Plans.
    f.store
        .contents()
        .launches
        .get_mut(&id)
        .unwrap()
        .body
        .cleanup
        .plan_removed = false;
    let now = f.clock.now_ms();
    f.env()
        .store
        .lease(id, "busy", now, now + 1000)
        .await
        .unwrap()
        .unwrap();
    let mut fresh = f.request("fresh", 'a');
    fresh.node_token_hash = NodeToken::from_bytes([2; 32]).hash();
    let busy = refused(f.start_with(&fresh).await);
    assert_eq!(busy.code, Code::CleanupPending);
    assert!(busy.launch.is_none());
    assert!(!busy.to_string().contains("plan secret"));
    assert_eq!(f.leftovers(), (1, 1));
    f.clock.advance_ms(1001);
    let next = f.start_with(&fresh).await.unwrap();
    assert_ne!(next.id, id);
    assert_eq!(f.launch(id).state, LaunchState::Failed);
    assert_eq!(f.launch(next.id).machine, BASE);
    assert!(f.provider.calls_of(Call::RemovePlan).is_empty());
    assert_eq!(f.leftovers(), (0, 1));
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
