//! The merge queue runner's machine comes up from the base snapshot with
//! the node the snapshot had running, at the snapshot's size. boxd
//! reboots it to resize it, and the node doesn't come back: the hub
//! starts it before the claim, which a node that isn't there refuses.

use super::*;
use crate::fleet::CLAIM_COMMAND;
use crate::provider::{MachineOrigin, NewMachine, VmProvider};
use crate::queue_runner::RunnerPlan;
use aura_config::{MachineSize, QueueRunnerConfig};
use aura_core_protocol::cloud::{NodeClaim, NODE_PROTOCOL};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The plan of `o/r`'s runner at `size`, from the base snapshot.
fn plan(size: MachineSize) -> RunnerPlan {
    RunnerPlan {
        config: QueueRunnerConfig::default(),
        size,
        install: "i1".into(),
        repo: "o/r".into(),
        origin: MachineOrigin::Snapshot("aura-base".into()),
        secrets: Vec::new(),
        env: BTreeMap::new(),
    }
}

/// A hub whose boxd has the base snapshot of a 4x16 machine, where a
/// machine's node runs until a resize reboots it and runs again once
/// started; with how many times one was started.
pub(super) async fn hub_with_base() -> (
    Arc<CloudHub>,
    FakeProvider,
    Arc<AtomicUsize>,
    tempfile::TempDir,
) {
    let (hub, fake, dir) = hub();
    let builder = NewMachine {
        size: MachineSize::S4x16,
        ..NewMachine::named("aura-base-build")
    };
    let builder = fake
        .create(&builder, &MachineOrigin::Fresh)
        .await
        .expect("builder");
    fake.save_snapshot(&builder.name, "aura-base")
        .await
        .expect("base");
    let starts = Arc::new(AtomicUsize::new(0));
    let (boxd, started) = (fake.clone(), Arc::clone(&starts));
    fake.on_exec(Arc::new(move |_, command, stdin| {
        let up = boxd.calls_matching("Resize(").len() <= started.load(Ordering::SeqCst);
        let output = |exit_code, stdout: Vec<u8>, stderr: &[u8]| crate::ExecOutput {
            exit_code,
            stdout,
            stderr: stderr.to_vec(),
        };
        if command == CLAIM_COMMAND {
            if !up {
                return output(1, Vec::new(), b"Error: Connection refused (os error 111)");
            }
            let claim: NodeClaim =
                serde_json::from_slice(stdin.unwrap_or_default()).expect("claim");
            let answer = serde_json::json!({
                "node_id": claim.node_id, "port": 8080, "sealed": 0,
                "protocol": NODE_PROTOCOL, "tools": [], "build": null,
            });
            return output(0, serde_json::to_vec(&answer).expect("json"), b"");
        }
        if command.contains("nohup aura run") {
            started.fetch_add(1, Ordering::SeqCst);
            return output(0, Vec::new(), b"");
        }
        if command.contains("/health") {
            return output(if up { 0 } else { 7 }, Vec::new(), b"");
        }
        output(0, Vec::new(), b"")
    }));
    (hub, fake, starts, dir)
}

#[tokio::test]
async fn a_runner_boxd_rebooted_to_resize_has_its_node_started_before_its_claim() {
    let (hub, fake, starts, _dir) = hub_with_base().await;

    let (machine, quiet) = hub
        .runner_machine(&plan(MachineSize::S8x32), &BootReporter::none())
        .await
        .expect("runner machine");

    assert!(quiet, "made just now");
    assert_eq!(machine.vcpu, MachineSize::S8x32.vcpu());
    assert_eq!(fake.calls_matching("Resize(").len(), 1);
    assert_eq!(starts.load(Ordering::SeqCst), 1, "its node started again");
    hub.fleet
        .claim_machine(&machine, None, aura_core_protocol::cloud::NodeRole::Runner)
        .await
        .expect("its node takes the claim");
}

#[tokio::test]
async fn a_runner_whose_node_answers_keeps_it() {
    let (hub, fake, starts, _dir) = hub_with_base().await;

    let (machine, _) = hub
        .runner_machine(&plan(MachineSize::S4x16), &BootReporter::none())
        .await
        .expect("runner machine");

    assert!(fake.calls_matching("Resize(").is_empty(), "at its size");
    assert_eq!(starts.load(Ordering::SeqCst), 0, "the snapshot's node runs");
    hub.fleet
        .claim_machine(&machine, None, aura_core_protocol::cloud::NodeRole::Runner)
        .await
        .expect("claimed");
}

#[tokio::test]
async fn a_recycled_runner_sleeps_first_and_starts_again_as_a_woken_one() {
    let (hub, fake, _starts, _dir) = hub_with_base().await;
    let (machine, _) = hub
        .runner_machine(&plan(MachineSize::S4x16), &BootReporter::none())
        .await
        .expect("runner machine");

    hub.put_to_sleep(&machine.name).await.expect("asleep");
    assert_eq!(fake.calls_matching("Hibernate(").len(), 1);
    hub.put_to_sleep(&machine.name)
        .await
        .expect("asleep already");
    assert_eq!(
        fake.calls_matching("Hibernate(").len(),
        1,
        "a sleeping one is left as it is"
    );

    let (again, quiet) = hub
        .runner_machine(&plan(MachineSize::S4x16), &BootReporter::none())
        .await
        .expect("woken");
    assert!(quiet, "woken: it gets the hub's build before its claim");
    assert_eq!(again.name, machine.name, "the same machine and disk");
    assert_eq!(fake.calls_matching("Wake(").len(), 1);
}

#[tokio::test]
async fn a_runner_found_running_without_its_node_has_it_started() {
    let (hub, fake, starts, _dir) = hub_with_base().await;
    let (machine, _) = hub
        .runner_machine(&plan(MachineSize::S4x16), &BootReporter::none())
        .await
        .expect("runner machine");
    fake.resize(&machine.name, MachineSize::S4x16)
        .await
        .expect("a reboot by boxd");
    assert!(hub
        .fleet
        .claim_machine(&machine, None, aura_core_protocol::cloud::NodeRole::Runner)
        .await
        .is_err());

    let (again, quiet) = hub
        .runner_machine(&plan(MachineSize::S4x16), &BootReporter::none())
        .await
        .expect("found");

    assert!(!quiet, "found running");
    assert_eq!(again.name, machine.name);
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    hub.fleet
        .claim_machine(&again, None, aura_core_protocol::cloud::NodeRole::Runner)
        .await
        .expect("its node takes the claim");
}

#[tokio::test]
async fn a_runner_node_is_made_a_service_that_starts_at_boot_before_its_resize() {
    use crate::queue_runner::boot::{install_unit_script, NODE_UNIT};
    let (hub, fake, _starts, _dir) = hub_with_base().await;
    let given = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let inner = fake.exec_handler().expect("a handler");
    let seen = Arc::clone(&given);
    fake.on_exec(Arc::new(move |machine, command, stdin| {
        if command == install_unit_script() {
            seen.lock().push(stdin.unwrap_or_default().to_vec());
        }
        inner(machine, command, stdin)
    }));

    let (machine, _) = hub
        .runner_machine(&plan(MachineSize::S8x32), &BootReporter::none())
        .await
        .expect("runner machine");

    assert_eq!(*given.lock(), vec![NODE_UNIT.as_bytes().to_vec()]);
    let calls = fake.calls();
    let install = format!("Exec({}, {})", machine.name, install_unit_script());
    let installed = calls.iter().position(|c| c == &install).expect("installed");
    let resized = calls
        .iter()
        .position(|c| c.starts_with("Resize("))
        .expect("resized");
    assert!(
        installed < resized,
        "the resize's reboot starts it: {calls:?}"
    );
}

#[tokio::test]
async fn a_replaced_runner_gets_a_fresh_machine_under_the_same_name() {
    let (hub, fake, _starts, _dir) = hub_with_base().await;
    let (machine, _) = hub
        .runner_machine(&plan(MachineSize::S4x16), &BootReporter::none())
        .await
        .expect("runner machine");
    let made = fake.calls_matching("Create(").len();

    hub.destroy_runner_machine(&machine.name)
        .await
        .expect("destroyed");
    assert_eq!(fake.calls_matching("Destroy(").len(), 1);
    assert!(fake.get(&machine.name).await.expect("boxd").is_none());
    hub.destroy_runner_machine(&machine.name)
        .await
        .expect("gone already");
    assert_eq!(
        fake.calls_matching("Destroy(").len(),
        1,
        "a machine gone already is left as it is"
    );

    let (fresh, quiet) = hub
        .runner_machine(&plan(MachineSize::S4x16), &BootReporter::none())
        .await
        .expect("made again");
    assert!(
        quiet,
        "made just now: it gets the hub's build before its claim"
    );
    assert_eq!(
        fresh.name, machine.name,
        "the same name, so the same lease owner"
    );
    assert_eq!(
        fake.calls_matching("Create(").len(),
        made + 1,
        "a new machine"
    );
    assert!(fake.calls_matching("Wake(").is_empty(), "not a woken one");
}
