//! Every failure is cleaned: for each provider call and each way it can
//! fail, the launch ends ready, refused with nothing made, or failed with
//! the provider and the store empty; and every failure is well formed.

use super::{well_formed, Fixture};
use crate::fake::{Call, FakeFault};
use crate::phases::Failed;
use crate::wire::messages::ProviderStatus;
use crate::wire::LaunchState;

const CALLS: [Call; 10] = [
    Call::Get,
    Call::SnapshotReady,
    Call::Create,
    Call::Health,
    Call::StartNode,
    Call::Claim,
    Call::PinPort,
    Call::Challenge,
    Call::Retain,
    Call::Enroll,
];

const FAULTS: [FakeFault; 5] = [
    FakeFault::Error(ProviderStatus::PermissionDenied),
    FakeFault::Error(ProviderStatus::ResourceExhausted),
    FakeFault::Error(ProviderStatus::InvalidArgument),
    FakeFault::Timeout,
    FakeFault::LostReply,
];

#[tokio::test]
async fn every_fault_in_every_call_ends_ready_refused_or_clean() {
    for call in CALLS {
        for fault in FAULTS {
            // More times than a phase retries, so the phase gives up.
            for times in [1, 4] {
                let f = Fixture::new();
                f.provider.fail(call, fault, times);
                let id = match f.start().await {
                    Ok(view) => view.id,
                    Err(Failed::Launch(failure)) => {
                        well_formed(&failure);
                        assert_eq!(f.leftovers(), (0, 0), "{call:?} {fault:?}");
                        continue;
                    }
                    Err(other) => panic!("{call:?} {fault:?}: {other:?}"),
                };
                let view = f.run(id).await;
                match view.state {
                    LaunchState::ReadyServer => assert_eq!(f.leftovers(), (1, 1)),
                    LaunchState::Failed => {
                        assert_eq!(f.leftovers(), (0, 0), "{call:?} {fault:?} x{times}");
                        let failure = view.failure.expect("the headline");
                        well_formed(&failure);
                        assert_eq!(failure.launch, Some(id));
                    }
                    other => panic!("{call:?} {fault:?} x{times}: ended {other:?}"),
                }
            }
        }
    }
}

#[tokio::test]
async fn a_failing_destroy_keeps_cleanup_pending_until_it_works() {
    let f = Fixture::new();
    f.node.script().start_exit = 1;
    f.provider
        .fail(Call::Destroy, FakeFault::Error(ProviderStatus::Internal), 3);
    let id = f.start().await.unwrap().id;
    let view = f.advance(id).await.unwrap();
    assert_eq!(view.state, LaunchState::CleanupPending, "{view:?}");
    assert_eq!(
        view.failure.as_ref().unwrap().code,
        crate::wire::Code::NodeStartFailed
    );
    let shown = view
        .failure
        .clone()
        .unwrap()
        .with_cleanup(view.cleanup.clone())
        .to_string();
    assert!(shown.contains("still exists"), "{shown}");
    let view = f.run(id).await;
    assert_eq!(view.state, LaunchState::Failed);
    assert_eq!(
        view.failure.unwrap().code,
        crate::wire::Code::NodeStartFailed,
        "headline kept"
    );
    assert_eq!(f.leftovers(), (0, 0));
}
