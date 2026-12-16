//! A new machine whose snapshot has an older aura than the hub's gets the
//! hub's build before its node is first claimed: its first turn runs on
//! it, without waiting for an update.

use super::*;
use crate::fleet::build_upload::{unpack, STAGED_PACKED, UNPACK_STAGED};
use crate::fleet::update::STAGED_BINARY;

/// Answers claims as a current node does, and every other command with
/// success.
fn claims_and_commands(fake: &FakeProvider) {
    fake.on_exec(std::sync::Arc::new(|machine, command, stdin| {
        if command != CLAIM_COMMAND {
            return crate::ExecOutput::default();
        }
        let claim: NodeClaim = serde_json::from_slice(stdin.unwrap_or_default()).expect("claim");
        assert_eq!(claim.node_id, machine);
        claimed(&claim, NODE_PROTOCOL)
    }));
}

#[tokio::test]
async fn a_new_machine_gets_the_hubs_build_before_its_first_claim() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    claims_and_commands(&fake);
    let mut ask = request("aa", MachineOrigin::Fresh);
    ask.update_to = Some(b"the hub's aura".to_vec());
    let view = fleet
        .provision_reported(ask, &BootReporter::none())
        .await
        .expect("provisioned");
    assert_eq!(view.state, VmState::Ready);
    let packed = fake
        .file(&view.machine.name, STAGED_PACKED)
        .expect("the build was uploaded packed");
    assert_eq!(unpack(&packed), b"the hub's aura");
    let calls = fake.calls();
    let at = |needle: &str| {
        calls
            .iter()
            .position(|call| call.contains(needle))
            .unwrap_or_else(|| panic!("{needle} not called: {calls:?}"))
    };
    assert!(
        at(UNPACK_STAGED) < at("install -m 0755 /tmp/aura.update")
            && at("install -m 0755 /tmp/aura.update") < at(CLAIM_COMMAND),
        "{calls:?}"
    );
}

#[tokio::test]
async fn a_machine_already_on_the_hubs_build_is_claimed_as_it_is() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    let view = fleet
        .provision_reported(request("aa", MachineOrigin::Fresh), &BootReporter::none())
        .await
        .expect("provisioned");
    assert_eq!(fake.file(&view.machine.name, STAGED_PACKED), None);
    assert_eq!(fake.file(&view.machine.name, STAGED_BINARY), None);
    assert!(!fake.calls().iter().any(|call| call.contains("aura.update")));
}

#[tokio::test]
async fn a_build_that_does_not_install_fails_the_start_and_leaves_no_machine() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    fake.on_exec(std::sync::Arc::new(|_, command, _| {
        let installs = command.contains("install -m 0755 /tmp/aura.update");
        crate::ExecOutput {
            exit_code: i32::from(installs) * 126,
            stdout: Vec::new(),
            stderr: if installs {
                b"cannot execute binary file".to_vec()
            } else {
                Vec::new()
            },
        }
    }));
    let mut ask = request("aa", MachineOrigin::Fresh);
    ask.update_to = Some(b"broken".to_vec());
    let err = fleet
        .provision_reported(ask, &BootReporter::none())
        .await
        .expect_err("failed");
    assert!(
        err.to_string().contains("cannot execute binary file"),
        "{err}"
    );
    assert!(fake.machine_names().is_empty(), "the machine is gone");
}

#[tokio::test]
async fn a_build_that_does_not_unpack_fails_the_start_before_any_install() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    fake.on_exec(std::sync::Arc::new(|_, command, _| {
        let unpacks = command == UNPACK_STAGED;
        crate::ExecOutput {
            exit_code: i32::from(unpacks),
            stdout: Vec::new(),
            stderr: if unpacks {
                b"gzip: /tmp/aura.update.gz: unexpected end of file".to_vec()
            } else {
                Vec::new()
            },
        }
    }));
    let mut ask = request("aa", MachineOrigin::Fresh);
    ask.update_to = Some(b"the hub's aura".to_vec());
    let err = fleet
        .provision_reported(ask, &BootReporter::none())
        .await
        .expect_err("failed");
    assert!(err.to_string().contains("unexpected end of file"), "{err}");
    assert!(!fake
        .calls()
        .iter()
        .any(|call| call.contains("install -m 0755")));
    assert!(fake.machine_names().is_empty(), "the machine is gone");
}

#[tokio::test]
async fn new_machines_get_the_hubs_build_two_at_a_time() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    claims_and_commands(&fake);
    fake.upload_slowly(Duration::from_millis(40));
    let mut shown = Vec::new();
    let starts = ["aa", "bb", "cc", "dd", "ee"].map(|agent| {
        let mut ask = request(agent, MachineOrigin::Fresh);
        ask.update_to = Some(b"the hub's aura".to_vec());
        let (boot, rx) = BootReporter::channel();
        shown.push(rx);
        (ask, boot)
    });
    let made = futures_util::future::join_all(
        starts
            .iter()
            .map(|(ask, boot)| fleet.provision_reported(ask.clone(), boot)),
    )
    .await;
    for view in made {
        assert_eq!(view.expect("provisioned").state, VmState::Ready);
    }
    assert_eq!(fake.most_uploads_at_once(), 2, "{:?}", fake.calls());
    let waited = shown
        .iter_mut()
        .map(drain)
        .filter(|events| {
            events.iter().any(|event| {
                matches!(event, BootEvent::Waiting { what: Some(what), .. } if what.contains("other machines"))
            })
        })
        .count();
    assert_eq!(waited, 3, "the starts after the first two wait their turn");
}
