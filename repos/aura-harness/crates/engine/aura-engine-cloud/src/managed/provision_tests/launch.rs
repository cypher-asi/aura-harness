//! A managed start through `/v1/cloud/launches`: the fleet provisions,
//! probes and publishes a launched machine and records it ready; a failed
//! probe cancels the launch, which cleans the machine and its reservation.

use super::*;
use crate::{BootEvent, BootReporter, BootStage, StageState};

#[tokio::test]
async fn a_launched_machine_is_probed_published_and_recorded_ready() {
    let (node, mut calls) = released_probe("success");
    let f = fixture(node).await;
    let view = f.fleet.provision(request()).await.unwrap();
    check_probe_calls(&mut calls);
    assert_eq!(view.state, VmState::Ready);
    assert!(f.fleet.node_token(AGENT).is_some());
    assert_eq!(f.launch_state(), Some(LaunchState::Ready));
    assert_eq!(f.backend.provider.state().vms.len(), 1);
    assert!(f
        .ledger
        .rows()
        .iter()
        .any(|row| row.1.event == VmEvent::Claimed));
    f.no_old_path();
}

#[tokio::test]
async fn a_failed_probe_cancels_the_launch_and_leaves_nothing() {
    let (node, mut calls) = released_probe("failure");
    let f = fixture(node).await;
    assert!(matches!(
        f.fleet.provision(request()).await,
        Err(CloudError::Node { .. })
    ));
    check_probe_calls(&mut calls);
    f.discarded().await;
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
