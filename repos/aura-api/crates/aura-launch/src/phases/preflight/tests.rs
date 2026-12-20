use crate::fake::{Call, FakeFault};
use crate::phases::tests::{refused, Fixture};
use crate::wire::messages::ProviderStatus;
use crate::wire::{Code, Next, Phase};

/// A prerequisite to take away, what the message says, and the next step.
type Missing = (fn(&mut Fixture), &'static str, Next);

#[tokio::test]
async fn each_missing_prerequisite_is_named_and_nothing_is_made() {
    let schema = |f: &mut Fixture| f.prerequisites.schema = 12;
    let release = |f: &mut Fixture| f.prerequisites.release = None;
    let building = |f: &mut Fixture| f.provider.state().snapshot_ready = false;
    let denied = |f: &mut Fixture| {
        f.provider.fail(
            Call::Get,
            FakeFault::Error(ProviderStatus::PermissionDenied),
            1,
        );
    };
    let table: [Missing; 4] = [
        (
            schema,
            "schema is at 12, launch needs 13",
            Next::ContactSupport,
        ),
        (
            release,
            "no cloud release has been published",
            Next::ContactSupport,
        ),
        (
            building,
            "snapshot `release-1` is not ready",
            Next::RetryAfter,
        ),
        (
            denied,
            "GetVm returned PermissionDenied",
            Next::ContactSupport,
        ),
    ];
    for (missing, said, next) in table {
        let mut f = Fixture::new();
        missing(&mut f);
        let failure = refused(f.start().await);
        assert_eq!(
            (failure.phase, &failure.code, failure.next),
            (Phase::Preflight, &Code::ServiceNotReady, next)
        );
        assert!(failure.message.contains(said), "{}", failure.message);
        assert_eq!(f.leftovers(), (0, 0));
        assert!(f.provider.calls_of(Call::Create).is_empty());
    }
}

#[tokio::test]
async fn with_everything_present_the_release_is_pinned() {
    let f = Fixture::new();
    let view = f.start().await.unwrap();
    let launch = f.launch(view.id);
    assert_eq!(launch.body.release, crate::phases::tests::release());
    assert_eq!(launch.phase, Phase::Create);
}
