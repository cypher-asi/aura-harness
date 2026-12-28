//! An archived registry entry can still own the live channel chat.
//! A move left in that state is immediately eligible for managed recall.

use super::*;
use crate::event_loop::subagents::lock;
use aura_engine_cloud::{hub::CloudHub, snapshots::AuraBinary, FakeProvider};

fn close_channel(fixture: &Fixture, agent: AgentId) {
    let store = fixture.hub.channels.as_ref().unwrap();
    store
        .archive(
            &store.channel_of(&agent).unwrap().unwrap(),
            chrono::Utc::now(),
        )
        .unwrap();
}

#[tokio::test]
async fn selecting_cloud_reactivates_the_live_coordinator_before_or_after_connection() {
    for connecting in [true, false] {
        let (fixture, mut commands) = fixture();
        let dir = TempDir::new().unwrap();
        let agent = coordinator(&fixture, dir.path()).await;
        let member = channels::add_agent(&fixture.hub, agent, "reviewer")
            .unwrap()
            .agent_id();
        {
            let mut registry = lock(&fixture.hub.registry);
            registry.archive(member).unwrap();
            registry.archive(agent).unwrap();
        }
        let (hub, fake) = super::super::cancelled_starts::hub_placing(agent, dir.path()).await;
        resumed::allow_claim(&fake);
        let mut b = borrowed(&fixture);
        let mut state = loop_state(&fixture, &mut b);
        if connecting {
            state
                .cloud
                .connect_for_test(Arc::clone(&hub), tokio::spawn(async {}));
        } else {
            state.cloud = cloud::CloudState::with_hub(Arc::clone(&hub));
        }
        let hubs = Scripted::answering(vec![Ok(ready("aura-hub-u1"))]);
        with_hubs(&state, &hubs);
        flip(&mut state, agent, PlacementView::Cloud).await;
        if connecting {
            let connected = state.cloud.connected().await;
            cloud::finish_connection(&mut state, connected, true).await;
        }
        let done = said(&mut commands, agent, "").await;
        assert!(done.contains("Your cloud hub is ready"), "{done}");
        assert!(!lock_registry_agent(&fixture, agent).archived);
        assert!(lock_registry_agent(&fixture, member).archived);
        assert!(cloud::kept_agents(&state, &hub).contains(&agent.to_hex()));
        assert_eq!(*hubs.calls.lock(), (0, 1));
    }
}

#[tokio::test]
async fn an_archive_after_the_click_cancels_the_pending_move() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let agent = coordinator(&fixture, dir.path()).await;
    let (hub, _) = super::super::cancelled_starts::hub_placing(agent, dir.path()).await;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    state.cloud.connect_for_test(hub, tokio::spawn(async {}));
    let hubs = making();
    with_hubs(&state, &hubs);
    flip(&mut state, agent, PlacementView::Cloud).await;
    lock(&fixture.hub.registry).archive(agent).unwrap();
    let connected = state.cloud.connected().await;
    cloud::finish_connection(&mut state, connected, true).await;
    said(&mut commands, agent, "archived while reconnecting").await;
    assert!(lock_registry_agent(&fixture, agent).archived);
    assert_eq!(*hubs.calls.lock(), (0, 0));
}

#[tokio::test]
async fn a_cloud_click_does_not_restore_an_archived_worker_or_channel() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let agent = coordinator(&fixture, dir.path()).await;
    let member = channels::add_agent(&fixture.hub, agent, "reviewer")
        .unwrap()
        .agent_id();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    already_placed(&mut state, agent, dir.path()).await;
    let hubs = making();
    with_hubs(&state, &hubs);
    lock(&fixture.hub.registry).archive(member).unwrap();
    flip(&mut state, member, PlacementView::Cloud).await;
    said(&mut commands, member, "Restore this agent").await;
    close_channel(&fixture, agent);
    lock(&fixture.hub.registry).archive(agent).unwrap();
    flip(&mut state, agent, PlacementView::Cloud).await;
    said(&mut commands, agent, "Restore this agent").await;
    assert!(lock_registry_agent(&fixture, agent).archived);
    assert!(lock_registry_agent(&fixture, member).archived);
    assert_eq!(*hubs.calls.lock(), (0, 0));
}

#[tokio::test]
async fn a_ready_hub_cannot_report_an_archived_placement_as_running() {
    for archive_channel in [false, true] {
        archive_while_activating(archive_channel).await;
    }
}

async fn archive_while_activating(archive_channel: bool) {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let agent = coordinator(&fixture, dir.path()).await;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    already_placed(&mut state, agent, dir.path()).await;
    let hubs = Scripted::answering(vec![Ok(view("making", "build", "Installing"))]);
    with_hubs(&state, &hubs);
    flip(&mut state, agent, PlacementView::Cloud).await;
    tokio::time::timeout(Duration::from_secs(3), async {
        while hubs.makes() == 0 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
    if archive_channel {
        close_channel(&fixture, agent);
    } else {
        lock(&fixture.hub.registry).archive(agent).unwrap();
    }
    *hubs.steps.lock() = [Ok(ready("aura-hub-u1"))].into();
    loop {
        let (_, update) = next_boot(&mut commands).await;
        if let BootUpdate::End { ok, summary } = update {
            assert!(!ok && summary.contains("archived"), "{summary}");
            assert!(!summary.contains("already runs in the cloud"));
            break;
        }
    }
}

#[tokio::test]
async fn archiving_just_the_channel_during_reconnection_cancels_hub_activation() {
    let (fixture, mut commands) = fixture();
    let dir = TempDir::new().unwrap();
    let agent = coordinator(&fixture, dir.path()).await;
    let (hub, _) = super::super::cancelled_starts::hub_placing(agent, dir.path()).await;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    state.cloud.connect_for_test(hub, tokio::spawn(async {}));
    let hubs = making();
    with_hubs(&state, &hubs);
    flip(&mut state, agent, PlacementView::Cloud).await;
    close_channel(&fixture, agent);
    let connected = state.cloud.connected().await;
    cloud::finish_connection(&mut state, connected, true).await;
    said(&mut commands, agent, "no active channel").await;
    assert!(!lock_registry_agent(&fixture, agent).archived);
    assert_eq!(*hubs.calls.lock(), (0, 0));
}

// The archived agent had a saved placement. Startup skipped adoption,
// so a placement file alone cannot establish that it still has a VM.
#[tokio::test]
async fn a_restored_coordinator_reuses_only_a_confirmed_machine() {
    for exists in [false, true] {
        let (fixture, mut commands) = fixture();
        let dir = TempDir::new().unwrap();
        let agent = coordinator(&fixture, dir.path()).await;
        lock(&fixture.hub.registry).archive(agent).unwrap();
        let (_, fake) = super::super::cancelled_starts::hub_placing(agent, dir.path()).await;
        resumed::allow_claim(&fake);
        let provider = if exists { fake } else { FakeProvider::new() };
        let hub = CloudHub::new(
            aura_config::CloudConfig::defaults(),
            fixture.store.clone(),
            dir.path().join("cloud"),
            Arc::new(provider.clone()),
            AuraBinary::Installed,
        )
        .unwrap();
        assert!(hub.is_placed(agent) && hub.placement_identity(agent).is_none());
        let mut b = borrowed(&fixture);
        let mut state = loop_state(&fixture, &mut b);
        state.cloud = cloud::CloudState::with_hub(Arc::clone(&hub));
        let hubs = Scripted::answering(vec![Ok(ready("aura-hub-u1"))]);
        with_hubs(&state, &hubs);
        provider.refuse("GetVm");
        flip(&mut state, agent, PlacementView::Cloud).await;
        said(&mut commands, agent, "Could not reconnect").await;
        assert!(hub.is_placed(agent), "an outage keeps the placement");
        assert_eq!(hubs.makes(), 0);

        provider.allow("GetVm");
        flip(&mut state, agent, PlacementView::Cloud).await;
        let text = if exists {
            "Your cloud hub is ready"
        } else {
            "Could not reconnect"
        };
        said(&mut commands, agent, text).await;
        assert_eq!(hub.placement_identity(agent).is_some(), exists);
        assert_eq!(hub.is_placed(agent), exists);
        assert_eq!(hubs.makes(), usize::from(exists));
        assert!(provider.calls_matching("Create(").is_empty());
    }
}
