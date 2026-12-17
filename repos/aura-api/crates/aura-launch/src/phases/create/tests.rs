use crate::fake::{Call, FakeFault};
use crate::phases::tests::{Fixture, BASE};
use crate::wire::messages::ProviderStatus;
use crate::wire::{Code, LaunchState, Next, Phase};

#[tokio::test]
async fn with_no_machine_one_is_created_with_the_old_paths_labels() {
    let f = Fixture::new();
    let (id, _) = f.launched().await;
    assert_eq!(f.provider.calls_of(Call::Create), vec![BASE.to_owned()]);
    let launch = f.launch(id);
    let vm = f.provider.state().vms[BASE].clone();
    for (key, value) in [
        ("aura.user", "user-1"),
        ("aura.role", "agent"),
        ("aura.managed", "image-v1"),
        ("aura.owner", "0123abcd"),
        ("aura.install", "desktop"),
        ("aura.build", crate::phases::tests::BUILD),
    ] {
        assert_eq!(vm.labels.get(key).map(String::as_str), Some(value), "{key}");
    }
    assert_eq!(vm.labels["aura.agent"], launch.member);
    assert_eq!(vm.labels["aura.generation"], launch.generation);
}

#[tokio::test]
async fn a_machine_of_this_generation_is_adopted_not_made_again() {
    let f = Fixture::new();
    f.provider.fail(Call::Create, FakeFault::LostReply, 1);
    let id = f.start().await.unwrap().id;
    let first = f.advance(id).await.unwrap();
    assert_eq!(
        (first.phase, first.state),
        (Phase::Create, LaunchState::Pending)
    );
    assert_eq!(first.retry_after, Some(crate::phases::RETRY_SECS));
    let view = f.run(id).await;
    assert_eq!(view.state, LaunchState::ReadyServer);
    assert_eq!(
        f.provider.calls_of(Call::Create).len(),
        1,
        "adopted, one machine"
    );
    assert_eq!(f.leftovers(), (1, 1));
}

#[tokio::test]
async fn a_namesake_is_a_conflict_and_is_never_destroyed() {
    let f = Fixture::new();
    let id = f.start().await.unwrap().id;
    // Appears after reserve looked: another account's or an old launch's.
    f.provider.add_foreign(BASE, &"f".repeat(64));
    let view = f.run(id).await;
    assert_eq!(view.state, LaunchState::Failed);
    let failure = f.failure(id);
    assert_eq!(
        (failure.phase, &failure.code, failure.next),
        (Phase::Create, &Code::SlotConflict, Next::ContactSupport)
    );
    assert!(f.provider.calls_of(Call::Destroy).is_empty());
    assert!(
        f.provider.state().vms.contains_key(BASE),
        "the namesake stays"
    );
    assert!(
        f.store.contents().rows.is_empty(),
        "our reservation is released"
    );
}

#[tokio::test]
async fn a_quota_refusal_asks_an_admin_and_cleans_up() {
    let f = Fixture::new();
    f.provider.fail(
        Call::Create,
        FakeFault::Error(ProviderStatus::ResourceExhausted),
        1,
    );
    let (id, view) = f.launched().await;
    assert_eq!(view.state, LaunchState::Failed);
    let failure = f.failure(id);
    assert_eq!(
        (&failure.code, failure.next),
        (&Code::ProviderRefused, Next::AskAdmin)
    );
    assert!(
        failure
            .message
            .contains("CreateVm returned ResourceExhausted"),
        "{}",
        failure.message
    );
    assert_eq!(f.leftovers(), (0, 0));
}
