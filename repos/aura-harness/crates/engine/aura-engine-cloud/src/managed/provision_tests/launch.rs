//! A managed start through `/v1/cloud/launches`: the fleet provisions and
//! registers a launched machine, with no model turn, and it waits at
//! `ready_server` for the client phases (`managed/launch/client.rs`) to
//! record it ready. A refused launch makes nothing.

use super::*;
use crate::provider::BootstrappedAgent;
use crate::{BootEvent, BootReporter, BootStage, StageState};

#[tokio::test]
async fn a_launched_machine_is_registered_without_a_model_turn() {
    let (node, mut calls) = released_probe("success");
    let f = fixture(node).await;
    let (boot, mut events) = BootReporter::channel();
    let view = f.fleet.provision_reported(request(), &boot).await.unwrap();
    no_model_turn(&mut calls);
    assert_eq!(view.state, VmState::Ready);
    assert!(f.fleet.node_token(AGENT).is_some());
    assert_eq!(
        f.launch_state(),
        Some(LaunchState::ReadyServer),
        "ready waits"
    );
    assert_eq!(f.backend.provider.state().vms.len(), 1);
    assert!(f
        .ledger
        .rows()
        .iter()
        .any(|row| row.1.event == VmEvent::Claimed));
    assert!(matches!(
        stages(&mut events).as_slice(),
        [
            (BootStage::Quota, StageState::Skipped(_)),
            (BootStage::Create, StageState::Started),
            (BootStage::Create, StageState::Done { .. }),
            (BootStage::Configure, StageState::Skipped(_)),
            (BootStage::Claim, StageState::Skipped(_)),
        ]
    ));
    f.no_old_path();
}

fn stages(events: &mut UnboundedReceiver<BootEvent>) -> Vec<(BootStage, StageState)> {
    let mut rows = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let BootEvent::Stage { stage, state } = event {
            rows.push((stage, state));
        }
    }
    rows
}

/// A launch the API refuses fails the Create stage with the server's
/// message, makes nothing and is not retried.
#[tokio::test]
async fn a_refused_launch_fails_create_with_its_message_and_makes_nothing() {
    let backend = Arc::new(FakeBackend::default());
    backend.caller().access = aura_launch::phases::Access::NotWriter;
    let f = serve(Arc::clone(&backend), backend.router()).await;
    let (boot, mut events) = BootReporter::channel();
    let err = f
        .fleet
        .provision_reported(request(), &boot)
        .await
        .unwrap_err();
    assert!(matches!(err, CloudError::Launch(_)), "{err:?}");
    assert!(!err.is_retryable_launch());
    assert!(matches!(stages(&mut events).as_slice(), [
        (BootStage::Quota, StageState::Skipped(_)),
        (BootStage::Create, StageState::Started),
        (BootStage::Create, StageState::Failed(note))
    ] if note == &err.to_string()));
    assert!(backend.provider.state().vms.is_empty());
    assert!(f.ledger.rows().is_empty());
    f.no_old_path();
}

/// `machine` as a launch would hand it to register, with `token`.
fn launched_as(machine: MachineInfo, token: &str) -> BootstrappedAgent {
    BootstrappedAgent {
        machine,
        claimed: serde_json::from_value(json!({"node_id": BASE, "port": 8080, "sealed": 0}))
            .unwrap(),
        node_token: aura_config::BoxdToken::new(token),
    }
}

/// Register keeps one entry per agent: the same instance again is that
/// entry, untouched; another instance is a `HUB_STATE_CONFLICT` and
/// changes nothing.
#[tokio::test]
async fn register_reuses_the_same_instance_and_refuses_another() {
    let (node, _calls) = released_probe("success");
    let f = fixture(node).await;
    let view = f.fleet.provision(request()).await.unwrap();
    let token = f.fleet.node_token(AGENT).unwrap();
    assert_eq!(
        f.ledger.events(&view.ledger),
        [VmEvent::Created, VmEvent::Claimed]
    );
    let again = launched_as(view.machine.clone(), &"e".repeat(64));
    let reused = f.fleet.register_launched(&request(), again).unwrap();
    assert_eq!(reused.machine, view.machine);
    assert_eq!(f.fleet.node_token(AGENT), Some(token.clone()), "kept");
    let mut other = view.machine.clone();
    other.id = "another-instance".into();
    let err = f
        .fleet
        .register_launched(&request(), launched_as(other, &"e".repeat(64)))
        .unwrap_err();
    assert!(
        matches!(&err, CloudError::Launch(failure)
            if failure.code == aura_launch::wire::Code::HubStateConflict),
        "{err:?}"
    );
    assert_eq!(f.fleet.view(AGENT).unwrap().machine, view.machine);
    assert_eq!(f.fleet.node_token(AGENT), Some(token));
    assert_eq!(
        f.ledger.events(&view.ledger),
        [VmEvent::Created, VmEvent::Claimed],
        "no rows written"
    );
}
