//! An explicit Cloud move requires the saved machine to accept work before
//! the separate hub service can be reported ready.

use super::super::cancelled_starts::{placed_fixture, MACHINE};
use super::*;
use aura_core_protocol::cloud::{NodeClaim, NODE_PROTOCOL};
use aura_engine_cloud::{ExecOutput, FakeProvider, MachineStatus};

/// The cancelled-start fixture normally refuses every node claim.
pub(super) fn allow_claim(fake: &FakeProvider) {
    fake.on_exec(Arc::new(|_, command, stdin| {
        assert_eq!(command, aura_engine_cloud::fleet::CLAIM_COMMAND);
        let claim: NodeClaim = serde_json::from_slice(stdin.unwrap()).unwrap();
        ExecOutput {
            stdout: serde_json::to_vec(&serde_json::json!({
                "node_id": claim.node_id, "port": 8080, "sealed": 0,
                "protocol": NODE_PROTOCOL, "tools": ["git_ship"],
            }))
            .unwrap(),
            ..ExecOutput::default()
        }
    }));
}

#[tokio::test]
async fn a_sleeping_coordinator_must_wake_and_claim_before_hub_activation() {
    for accepts_claim in [false, true] {
        let (fixture, mut commands) = fixture();
        let dir = TempDir::new().unwrap();
        let agent = coordinator(&fixture, dir.path()).await;
        let (hub, fake) = placed_fixture(agent, dir.path(), Some(MachineStatus::Hibernated)).await;
        if accepts_claim {
            allow_claim(&fake);
        }
        let identity = hub.placement_identity(agent).unwrap();
        assert!(hub.ready_placement_identity(agent).is_none());
        let mut b = borrowed(&fixture);
        let mut state = loop_state(&fixture, &mut b);
        state.cloud = cloud::CloudState::with_hub(Arc::clone(&hub));
        let hubs = Scripted::answering(vec![Ok(ready("aura-hub-u1"))]);
        with_hubs(&state, &hubs);
        flip(&mut state, agent, PlacementView::Cloud).await;
        let done = said(&mut commands, agent, "").await;
        assert_eq!(
            done.contains("Your cloud hub is ready"),
            accepts_claim,
            "{done}"
        );
        assert_eq!(
            done.contains("Could not reconnect"),
            !accepts_claim,
            "{done}"
        );
        assert_eq!(hubs.makes(), usize::from(accepts_claim));
        assert_eq!(hub.placement_identity(agent), Some(identity));
        assert_eq!(hub.ready_placement_identity(agent).is_some(), accepts_claim);
        assert_eq!(fake.calls_matching("Wake("), [format!("Wake({MACHINE})")]);
        assert!(fake.calls_matching("Create(").is_empty());
        assert!(fake.calls_matching("Destroy(").is_empty());
    }
}

#[tokio::test]
async fn a_ready_hub_cannot_report_a_coordinator_that_fell_asleep_during_activation() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let agent = coordinator(&fixture, dir.path()).await;
    let (hub, fake) = placed_fixture(agent, dir.path(), Some(MachineStatus::Running)).await;
    allow_claim(&fake);
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    state.cloud = cloud::CloudState::with_hub(Arc::clone(&hub));
    let hubs = Scripted::answering(vec![Ok(view("making", "build", "Installing"))]);
    with_hubs(&state, &hubs);
    flip(&mut state, agent, PlacementView::Cloud).await;
    tokio::time::timeout(Duration::from_secs(3), async {
        while hubs.makes() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(hub.ready_placement_identity(agent).is_some());
    fake.set_status(MACHINE, MachineStatus::Hibernated);
    hub.fleet().poll().await;
    assert!(hub.ready_placement_identity(agent).is_none());
    *hubs.steps.lock() = [Ok(ready("aura-hub-u1"))].into();
    loop {
        let (_, update) = next_boot(&mut commands).await;
        if let BootUpdate::End { ok, summary } = update {
            assert!(!ok && summary.contains("no longer ready"), "{summary}");
            assert!(!summary.contains("already runs in the cloud"));
            break;
        }
    }
}
