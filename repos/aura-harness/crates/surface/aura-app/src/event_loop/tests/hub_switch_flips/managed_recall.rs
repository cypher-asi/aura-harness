//! Reproduce the coordinator recall that could start between placement
//! and the hub's final ready response.

use super::*;
use crate::event_loop::subagents::lock;
use aura_engine_cloud::MachineStatus;

#[tokio::test]
async fn a_live_coordinator_survives_archive_sweeps_before_any_cloud_click() {
    let (fixture, _commands) = fixture();
    let dir = TempDir::new().unwrap();
    let agent = coordinator(&fixture, dir.path()).await;
    lock(&fixture.hub.registry).archive(agent).unwrap();
    let (hub, fake) = super::super::cancelled_starts::placed_fixture(
        agent,
        dir.path(),
        Some(MachineStatus::Running),
    )
    .await;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    state.cloud = cloud::CloudState::with_hub(Arc::clone(&hub));
    let before = fake.calls();
    assert!(cloud::kept_agents(&state, &hub).contains(&agent.to_hex()));
    cloud::resume_archives(&state, 1000, false);
    cloud::resume_archives(&state, 2000, true);
    cloud::on_archive(&state, &[agent]);
    assert!(!state.cloud.is_moving(agent));
    assert!(hub.is_placed(agent));
    assert!(lock_registry_agent(&fixture, agent).archived);
    assert_eq!(fake.calls(), before);
}

#[tokio::test]
async fn a_cloud_move_survives_archive_sweeps_during_activation_and_after_ready() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let agent = coordinator(&fixture, dir.path()).await;
    lock(&fixture.hub.registry).archive(agent).unwrap();
    let (hub, fake) = super::super::cancelled_starts::placed_fixture(
        agent,
        dir.path(),
        Some(MachineStatus::Running),
    )
    .await;
    resumed::allow_claim(&fake);
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    state
        .cloud
        .connect_for_test(Arc::clone(&hub), tokio::spawn(async {}));
    let mut ended = state.cloud.take_ended();
    let hubs = Scripted::answering(vec![Ok(view("making", "build", "Installing"))]);
    with_hubs(&state, &hubs);
    flip(&mut state, agent, PlacementView::Cloud).await;
    let connected = state.cloud.connected().await;
    cloud::finish_connection(&mut state, connected, true).await;

    // Release the move mark exactly as the UI does. A held move would
    // hide the bug by preventing the archive worker from running.
    let placed = tokio::time::timeout(Duration::from_secs(5), ended.recv())
        .await
        .unwrap()
        .unwrap();
    cloud::handle_ended(&mut state, placed).await;
    assert!(!lock_registry_agent(&fixture, agent).archived);
    let before = fake.calls();
    cloud::resume_archives(&state, u64::MAX, true);
    assert!(!state.cloud.is_moving(agent));
    *hubs.steps.lock() = [Ok(ready("aura-hub-u1"))].into();
    let done = said(&mut commands, agent, "").await;
    assert!(done.contains("Your cloud hub is ready"), "{done}");
    cloud::resume_archives(&state, u64::MAX, true);
    assert!(ended.try_recv().is_err());
    assert!(!state.cloud.is_moving(agent));
    assert!(hub.is_placed(agent));
    assert_eq!(fake.calls(), before);
}
