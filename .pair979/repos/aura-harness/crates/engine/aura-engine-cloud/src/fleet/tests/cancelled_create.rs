//! A provision dropped before the fleet keeps its machine (a cancelled
//! start, one that took too long) leaves no machine behind.

use super::*;

/// Wait, bounded, until `done` holds, letting other tasks run.
async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let waited = tokio::time::timeout(Duration::from_secs(10), async {
        while !done() {
            tokio::task::yield_now().await;
        }
    })
    .await;
    assert!(waited.is_ok(), "never: {what}");
}

#[tokio::test]
async fn a_provision_dropped_while_its_machine_comes_up_destroys_the_machine() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    // Pending for as long as the test runs: the provision waits in Create.
    fake.boot_slowly(u32::MAX);
    let provision = tokio::spawn({
        let fleet = Arc::clone(&fleet);
        async move {
            fleet
                .provision_reported(request("aa", MachineOrigin::Fresh), &BootReporter::none())
                .await
        }
    });
    until("boxd made the machine", || !fake.machine_names().is_empty()).await;

    provision.abort();
    assert!(provision.await.expect_err("dropped").is_cancelled());
    until("the machine is destroyed", || {
        fake.machine_names().is_empty()
    })
    .await;
    assert!(!fleet.has("aa"), "the fleet never kept it");
    assert_eq!(
        fake.calls_matching("Destroy(").len(),
        1,
        "{:?}",
        fake.calls()
    );
}

#[tokio::test]
async fn a_provision_that_fails_keeps_todays_teardown() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    fake.set_machine_limit(0);
    let refused = fleet
        .provision_reported(request("aa", MachineOrigin::Fresh), &BootReporter::none())
        .await;
    assert!(refused.is_err(), "{refused:?}");
    tokio::task::yield_now().await;
    assert!(fake.machine_names().is_empty());
    assert!(
        fake.calls_matching("Destroy(").is_empty(),
        "{:?}",
        fake.calls()
    );
}

#[tokio::test]
async fn a_guard_over_a_kept_machine_destroys_nothing() {
    let fake = FakeProvider::new();
    let mut unkept = super::super::unkept::Unkept::new(Arc::new(fake.clone()));
    let spec = crate::provider::NewMachine::named("aura-kept");
    unkept
        .create(&spec, &MachineOrigin::Fresh)
        .await
        .expect("made");
    assert!(unkept.is_armed());
    unkept.disarm();
    drop(unkept);
    tokio::task::yield_now().await;
    assert_eq!(fake.machine_names(), ["aura-kept"]);
}
