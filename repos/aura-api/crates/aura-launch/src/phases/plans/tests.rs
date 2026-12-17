use crate::fake::{Call, FakeFault};
use crate::phases::tests::Fixture;
use crate::wire::messages::ProviderStatus;
use crate::wire::{Code, LaunchState, Next, Phase, PlanAccess};

fn with_claude() -> Fixture {
    let mut f = Fixture::new();
    f.plan = Some(PlanAccess::Claude {
        access_token: "plan-access".into(),
    });
    f
}

#[tokio::test]
async fn without_a_plan_nothing_is_attached() {
    let f = Fixture::new();
    let (_, view) = f.launched().await;
    assert_eq!(view.state, LaunchState::ReadyServer);
    assert!(f.provider.calls_of(Call::AttachPlan).is_empty());
}

#[tokio::test]
async fn a_plan_is_attached_once_and_named_in_the_claim() {
    let f = with_claude();
    let (id, view) = f.launched().await;
    assert_eq!(view.state, LaunchState::ReadyServer);
    let launch = f.launch(id);
    assert_eq!(launch.body.plan_templates.len(), 1);
    assert_eq!(f.provider.state().plan_secrets.len(), 1);
    let vm = f.provider.state().vms[&launch.machine].clone();
    assert_eq!(
        vm.labels.get("aura.plan").map(String::as_str),
        Some("claude")
    );
    // Cancelling removes the plan secret with the machine.
    f.cancel(id).await.unwrap();
    assert!(f.provider.state().plan_secrets.is_empty());
}

#[tokio::test]
async fn a_lost_attach_reply_attaches_the_same_secret_again() {
    let f = with_claude();
    f.provider.fail(Call::AttachPlan, FakeFault::LostReply, 1);
    let (_, view) = f.launched().await;
    assert_eq!(view.state, LaunchState::ReadyServer);
    assert_eq!(f.provider.calls_of(Call::AttachPlan).len(), 2);
    assert_eq!(f.provider.state().plan_secrets.len(), 1, "one secret");
}

#[tokio::test]
async fn a_refused_plan_asks_to_reconnect_and_cleans_up() {
    let f = with_claude();
    f.provider.fail(
        Call::AttachPlan,
        FakeFault::Error(ProviderStatus::PermissionDenied),
        1,
    );
    let (id, view) = f.launched().await;
    assert_eq!(view.state, LaunchState::Failed);
    let failure = f.failure(id);
    assert_eq!(
        (failure.phase, &failure.code, failure.next),
        (Phase::Plans, &Code::PlanSetupFailed, Next::SignIn)
    );
    assert!(
        failure.message.contains("Claude plan"),
        "{}",
        failure.message
    );
    assert_eq!(f.leftovers(), (0, 0));
}

#[tokio::test]
async fn an_advance_without_the_plan_access_asks_to_reconnect() {
    let mut f = with_claude();
    let id = f.start().await.unwrap().id;
    f.plan = None;
    let view = f.run(id).await;
    assert_eq!(view.state, LaunchState::Failed);
    assert_eq!(f.failure(id).next, Next::SignIn);
    assert!(
        f.provider.calls_of(Call::Create).is_empty(),
        "nothing made without it"
    );
}
