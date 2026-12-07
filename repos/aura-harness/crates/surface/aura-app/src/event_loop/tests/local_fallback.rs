use super::*;
use aura_engine_cloud::{hub::CloudHub, snapshots::AuraBinary, FakeProvider};
use aura_ui::host::HostAction;

fn cloud(fixture: &Fixture, dir: &TempDir, foreign: bool) -> (Arc<CloudHub>, FakeProvider) {
    let mut row = serde_json::json!({
        "zns": "0://member", "name": "member", "project": "p1",
        "project_dir": dir.path(), "machine": "unreachable",
    });
    row["children"] = serde_json::json!([fixture.first.to_hex()]);
    if foreign {
        row["owner"] = serde_json::json!({"kind": "zos", "user_id": "someone-else"});
    }
    std::fs::write(
        dir.path().join("placements.json"),
        serde_json::json!({
            "agents": { fixture.second.to_hex(): row }, "install": "test",
        })
        .to_string(),
    )
    .unwrap();
    let fake = FakeProvider::new();
    fake.refuse("GetVm");
    let hub = CloudHub::new(
        aura_config::CloudConfig::defaults(),
        fixture.store.clone(),
        dir.path().to_path_buf(),
        Arc::new(fake.clone()),
        AuraBinary::Installed,
    )
    .unwrap();
    (hub, fake)
}

#[tokio::test]
async fn local_fallback_works_during_startup_without_waiting_for_boxd() {
    let (fixture, _commands) = fixture();
    let dir = TempDir::new().unwrap();
    let (hub, fake) = cloud(&fixture, &dir, false);
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    state.cloud.read_saved_from(dir.path());
    state
        .cloud
        .connect_for_test(hub.clone(), tokio::spawn(std::future::pending()));
    subagents::lock(&fixture.hub.cloud_members).insert(fixture.second);
    handle_ui_event(
        &mut state,
        message(fixture.second, "slow during outage", true),
        &links,
    )
    .await;
    assert_eq!(state.queued.len(fixture.second), 1);
    fixture
        .hub
        .recovery
        .hold_for_cloud_binary(fixture.second, "boxd outage");
    let agent = fixture.second.to_hex();
    cloud::handle_host_action(&mut state, &agent, HostAction::MoveAnyway).await;
    assert!(hub.is_placed(fixture.second), "first press only warns");
    tokio::time::timeout(
        Duration::from_secs(2),
        cloud::handle_host_action(&mut state, &agent, HostAction::MoveAnyway),
    )
    .await
    .unwrap();
    assert!(!hub.is_placed(fixture.second));
    assert!(!subagents::lock(&fixture.hub.cloud_members).contains(&fixture.second));
    assert!(
        fake.calls().is_empty(),
        "no provider lookup, checkpoint, destroy or hibernate"
    );
    assert!(state.cloud.runs_here(fixture.second).await);
    assert!(!fixture.hub.recovery.is_held(fixture.second));
    assert!(
        fixture.hub.is_running(fixture.second),
        "queued work now runs locally"
    );
    fixture.gate.add_permits(1);
    let connected = tokio::time::timeout(Duration::from_secs(1), state.cloud.connected())
        .await
        .unwrap();
    assert!(connected.is_some(), "startup can resume immediately");
}

#[tokio::test]
async fn local_fallback_cannot_take_another_owners_machine() {
    let (fixture, _commands) = fixture();
    let dir = TempDir::new().unwrap();
    let (hub, fake) = cloud(&fixture, &dir, true);
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    state
        .cloud
        .connect_for_test(hub.clone(), tokio::spawn(std::future::pending()));
    for _ in 0..2 {
        cloud::handle_host_action(&mut state, &fixture.second.to_hex(), HostAction::MoveAnyway)
            .await;
    }
    assert!(hub.is_placed(fixture.second));
    assert!(hub.offline_machines(fixture.second).is_empty());
    subagents::lock(&fixture.hub.cloud_members).insert(fixture.first);
    for _ in 0..2 {
        cloud::handle_host_action(&mut state, &fixture.first.to_hex(), HostAction::LocalAll).await;
    }
    assert_eq!(hub.machine_root(fixture.first), Some(fixture.second));
    assert!(subagents::lock(&fixture.hub.cloud_members).contains(&fixture.first));
    assert!(fake.calls().is_empty());
}

#[tokio::test]
async fn local_fallback_bulk_unblocks_owned_members() {
    let (fixture, _commands) = fixture();
    let dir = TempDir::new().unwrap();
    let (hub, fake) = cloud(&fixture, &dir, false);
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);
    state
        .cloud
        .connect_for_test(hub.clone(), tokio::spawn(std::future::pending()));
    for _ in 0..2 {
        cloud::handle_host_action(&mut state, &fixture.second.to_hex(), HostAction::LocalAll).await;
    }
    assert!(!hub.is_placed(fixture.second));
    assert!(fake.calls().is_empty());
    assert!(
        tokio::time::timeout(Duration::from_secs(1), state.cloud.connected())
            .await
            .unwrap()
            .is_some()
    );
}
