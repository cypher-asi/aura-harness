//! The review before anything is made: who is named, what a decline
//! stops, and a survey boxd can't answer.

use super::*;
use crate::fake::FAKE_CALLER;

/// Add a machine of the user's that isn't isolated.
async fn add_unisolated(harness: &Harness, name: &str, shared: bool) {
    let spec = NewMachine {
        isolated: false,
        shared,
        ..NewMachine::named(name)
    };
    harness
        .fake
        .create(&spec, &MachineOrigin::Fresh)
        .await
        .expect("create");
}

/// Whether the run changed nothing: no machine made, no key minted, no
/// command run, nothing granted.
fn nothing_changed(harness: &Harness) {
    assert!(harness
        .fake
        .calls_matching(&format!("Create({HUB1}"))
        .is_empty());
    assert!(harness.fake.machine(HUB1).is_none());
    assert!(harness.fake.api_keys().is_empty());
    assert!(harness.seen.lock().is_empty(), "{:?}", harness.seen.lock());
    assert!(harness.grants.registered.lock().is_empty());
    assert!(harness.grants.granted.lock().is_empty());
    assert_eq!(*harness.steps.lock(), [ActivationStep::Review]);
}

#[tokio::test]
async fn other_members_and_unisolated_machines_are_named_and_confirmed() {
    let harness = Harness::new().await;
    harness.fake.add_member(FAKE_CALLER, "Me", "owner");
    harness.fake.add_member("user-ada", "Ada", "admin");
    add_unisolated(&harness, "dev-box", false).await;
    add_unisolated(&harness, "team-box", true).await;
    harness.run_minting().await.expect("activated");
    let shown = harness.confirmer.shown.lock().clone();
    let [exposure] = shown.as_slice() else {
        panic!("asked once: {shown:?}");
    };
    let members: Vec<&str> = exposure.members.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(members, ["Ada"], "the user isn't named");
    let machines: Vec<(&str, bool)> = exposure
        .machines
        .iter()
        .map(|m| (m.name.as_str(), m.shared))
        .collect();
    assert_eq!(
        machines,
        [("dev-box", false), ("team-box", true)],
        "isolated machines (the build holder) aren't named"
    );
    let text = exposure.describe();
    assert!(text.contains("Ada (admin)"), "{text}");
    assert!(text.contains("dev-box (private, yours)"), "{text}");
    assert!(text.contains("team-box (shared;"), "{text}");
    assert_private_hub(&harness);
    assert!(handed_over(&harness).is_some());
}

#[tokio::test]
async fn a_decline_stops_the_run_before_anything_changes() {
    let harness = Harness::new().await;
    harness.fake.add_member("user-ada", "Ada", "member");
    *harness.confirmer.declines.lock() = Some("you said no".into());
    let err = harness.run_minting().await.expect_err("declined");
    assert!(
        matches!(err, ActivationError::NotConfirmed { .. }),
        "{err}"
    );
    let text = err.to_string();
    assert!(text.contains("before anything changed"), "{text}");
    assert!(text.contains("you said no"), "{text}");
    nothing_changed(&harness);
}

#[tokio::test]
async fn an_unisolated_machine_alone_is_asked_about() {
    let harness = Harness::new().await;
    add_unisolated(&harness, "dev-box", false).await;
    *harness.confirmer.declines.lock() = Some("no".into());
    let err = harness.run_minting().await.expect_err("declined");
    assert!(matches!(err, ActivationError::NotConfirmed { .. }));
    let shown = harness.confirmer.shown.lock().clone();
    assert!(shown[0].members.is_empty() && shown[0].machines.len() == 1);
    nothing_changed(&harness);
}

#[tokio::test]
async fn a_roster_boxd_cant_give_stops_the_run_unasked() {
    let harness = Harness::new().await;
    harness.fake.refuse("GetOrgMembers");
    let err = harness.run_minting().await.expect_err("no roster");
    assert!(
        matches!(
            err,
            ActivationError::Provider {
                op: "GetOrgMembers",
                ..
            }
        ),
        "{err}"
    );
    assert!(harness.confirmer.shown.lock().is_empty());
    nothing_changed(&harness);
}
