//! A new machine whose snapshot has an older aura than the hub's gets the
//! hub's build before its node is first claimed: its first turn runs on
//! it, without waiting for an update.

use super::*;
use crate::fleet::update::STAGED_BINARY;

#[tokio::test]
async fn a_new_machine_gets_the_hubs_build_before_its_first_claim() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    fake.on_exec(std::sync::Arc::new(|machine, command, stdin| {
        if command != CLAIM_COMMAND {
            return crate::ExecOutput::default();
        }
        let claim: NodeClaim = serde_json::from_slice(stdin.unwrap_or_default()).expect("claim");
        assert_eq!(claim.node_id, machine);
        claimed(&claim, NODE_PROTOCOL)
    }));
    let mut ask = request("aa", MachineOrigin::Fresh);
    ask.update_to = Some(b"the hub's aura".to_vec());
    let view = fleet
        .provision_reported(ask, &BootReporter::none())
        .await
        .expect("provisioned");
    assert_eq!(view.state, VmState::Ready);
    assert!(fake
        .calls()
        .iter()
        .any(|call| call == &format!("Upload({}, {STAGED_BINARY})", view.machine.name)));
    let calls = fake.calls();
    let at = |needle: &str| {
        calls
            .iter()
            .position(|call| call.contains(needle))
            .unwrap_or_else(|| panic!("{needle} not called: {calls:?}"))
    };
    assert!(
        at("install -m 0755 /tmp/aura.update") < at(CLAIM_COMMAND),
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
    assert_eq!(fake.file(&view.machine.name, STAGED_BINARY), None);
    assert!(!fake.calls().iter().any(|call| call.contains("aura.update")));
}

#[tokio::test]
async fn a_build_that_does_not_install_fails_the_start_and_leaves_no_machine() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    fake.on_exec(std::sync::Arc::new(|_, command, _| crate::ExecOutput {
        exit_code: i32::from(command.contains("aura.update")) * 126,
        stdout: Vec::new(),
        stderr: if command.contains("aura.update") {
            b"cannot execute binary file".to_vec()
        } else {
            Vec::new()
        },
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
