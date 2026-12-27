use crate::fake::{Call, FakeFault};
use crate::phases::tests::Fixture;
use crate::wire::messages::ProviderStatus;
use crate::wire::{Code, LaunchState, Phase};

#[tokio::test]
async fn an_explicit_enrollment_must_still_match_the_pinned_release() {
    use crate::phases::{enroll, tests::refused};
    use crate::wire::EnrollRequest;

    let f = Fixture::new();
    let (id, _) = f.launched().await;
    let machine = f.launch(id).machine;
    let request = EnrollRequest {
        protocol: 1,
        node_token: f.token.clone(),
    };
    f.provider
        .state()
        .vms
        .get_mut(&machine)
        .unwrap()
        .labels
        .remove("aura.build");
    let failure = refused(enroll(f.env(), id, &request, &f.owner()).await);
    assert_eq!(failure.code, Code::SlotConflict);
    assert_eq!((failure.phase, failure.launch), (Phase::Secure, Some(id)));
    assert_eq!(f.provider.calls_of(Call::Enroll).len(), 1);
    assert_eq!(f.launch(id).state, LaunchState::ReadyServer);
}

#[tokio::test]
async fn each_sub_step_that_fails_is_named() {
    let table = [
        (Call::PinPort, "pinning the proxy port"),
        (Call::Challenge, "turning off the browser challenge"),
        (Call::Retain, "retaining the instance"),
        (Call::Enroll, "enrolling recovery"),
    ];
    for (call, step) in table {
        let f = Fixture::new();
        f.provider.fail(call, FakeFault::Timeout, 10);
        let (id, view) = f.launched().await;
        assert_eq!(view.state, LaunchState::Failed, "{call:?}");
        let failure = f.failure(id);
        assert_eq!(
            (failure.phase, &failure.code),
            (Phase::Secure, &Code::SecureFailed)
        );
        assert!(failure.message.contains(step), "{}", failure.message);
        assert_eq!(f.leftovers(), (0, 0));
    }
}

#[tokio::test]
async fn a_refused_sub_step_names_the_provider_operation() {
    let f = Fixture::new();
    f.provider.fail(
        Call::Retain,
        FakeFault::Error(ProviderStatus::PermissionDenied),
        1,
    );
    let (id, _) = f.launched().await;
    let failure = f.failure(id);
    assert_eq!(failure.code, Code::ProviderRefused);
    assert!(
        failure
            .message
            .contains("RetainVm returned PermissionDenied"),
        "{}",
        failure.message
    );
}

#[tokio::test]
async fn enrollment_after_a_lost_reply_attaches_once_and_done_steps_are_skipped() {
    let f = Fixture::new();
    f.provider.fail(Call::Enroll, FakeFault::LostReply, 1);
    let (id, view) = f.launched().await;
    assert_eq!(view.state, LaunchState::ReadyServer);
    let instance = f.launch(id).instance.unwrap();
    assert_eq!(f.provider.calls_of(Call::Enroll).len(), 2);
    assert_eq!(f.provider.state().enrolled.len(), 1);
    assert!(f.provider.state().enrolled.contains(&instance));
    // The steps done before the lost reply ran once each.
    for call in [Call::PinPort, Call::Challenge, Call::Retain] {
        assert_eq!(f.provider.calls_of(call).len(), 1, "{call:?}");
    }
}

#[tokio::test]
async fn only_a_configured_members_machine_is_made_enrollable() {
    for (configured, labelled) in [(Some('a'), true), (Some('b'), false), (None, false)] {
        let f = Fixture::new();
        f.provider.state().recovery_member = configured.map(|c| c.to_string().repeat(64));
        let (id, view) = f.launched().await;
        assert_eq!(view.state, LaunchState::ReadyServer);
        let machine = f.launch(id).machine;
        let vm = f.provider.state().vms[&machine].clone();
        assert_eq!(
            vm.labels.contains_key("aura.recovery"),
            labelled,
            "{configured:?}"
        );
    }
}
