//! A hub can start while an assigned member sleeps. After a normal wake
//! there is no cached token and no outstanding turn to claim the node.
//! Exercise the production claim route without a socket or a real VM.

use super::*;
use crate::fleet::{MemoryLedger, VmFleet};
use crate::hub::tests::{adopt_machine_info, hub};
use crate::managed::fixture::{launch_provider, serve};
use crate::provider::ManagedBootstrap;
use aura_core_auth::Owner;
use aura_launch::fake::{FakeBackend, BASE};
use axum::{
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::Arc;

struct Restart {
    hub: Arc<CloudHub>,
    agent: AgentId,
    backend: Arc<FakeBackend>,
    inventory: Arc<Mutex<Value>>,
    _dir: tempfile::TempDir,
}

async fn restart() -> Restart {
    restart_with_wake(false).await
}

async fn restart_with_wake(allow_wake: bool) -> Restart {
    let (mut cloud, fake, dir) = hub();
    let backend = Arc::new(FakeBackend::default());
    let original = launch_provider(&dir, backend.router());
    let agent = AgentId::new([7; 32]);
    let hex = agent.to_hex();
    let owner = owner_tag(&Owner::Local);
    backend.caller().owner.clone_from(&owner);
    let install = cloud.placements.lock().install.clone();
    let slot = original
        .bootstrap(BASE, &hex, &owner, &install, None)
        .await
        .unwrap();
    original.ready(&slot.machine).await.unwrap();
    let inventory = Arc::new(Mutex::new(json!({
        "name": BASE, "status": "hibernated", "region": "test",
        "domain": slot.machine.domain, "labels": slot.machine.labels
    })));
    adopt_machine_info(&cloud, &fake, (agent, dir.path(), None), slot.machine).await;
    let routes = backend
        .router()
        .merge(inventory_route(inventory.clone(), allow_wake));
    let mut provider = launch_provider(&dir, routes);
    provider.health_origin = Some(serve(
        Router::new().route("/health", get(|| async { Json(json!({"status": "ok"})) })),
    ));
    let provider = Arc::new(provider);
    let new = Arc::get_mut(&mut cloud).unwrap();
    new.fleet = Arc::new(VmFleet::new(
        provider.clone(),
        Arc::new(MemoryLedger::default()),
        new.fleet.settings().clone(),
    ));
    new.managed = Some(provider);
    new.fleet
        .adopt(&hex, "0://scout", "p1", BASE, (&owner, vec![]), None)
        .await
        .unwrap();
    Restart {
        hub: cloud,
        agent,
        backend,
        inventory,
        _dir: dir,
    }
}

fn inventory_route(machine: Arc<Mutex<Value>>, allow_wake: bool) -> Router {
    Router::new().route(
        "/v1/cloud/vms",
        post(move |Json(body): Json<Value>| {
            let machine = Arc::clone(&machine);
            async move {
                if body == json!({"action": "wake", "name": BASE}) {
                    if !allow_wake {
                        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({})));
                    }
                    machine.lock()["status"] = json!("running");
                    return (StatusCode::OK, Json(json!({"machines": []})));
                }
                assert_eq!(body, json!({"action": "get", "name": BASE}));
                let current = machine.lock().clone();
                (StatusCode::OK, Json(json!({"machines":[current]})))
            }
        }),
    )
}

#[tokio::test]
async fn repeated_placement_wakes_and_claims_the_same_managed_slot() {
    let f = restart_with_wake(true).await;
    let hub = &f.hub;
    let boot = crate::BootReporter::none();
    let original = hub.placement_identity(f.agent).unwrap();
    assert!(hub.ready_placement_identity(f.agent).is_none());
    let view = hub.resume_saved_placement(f.agent, &boot).await.unwrap();
    assert!(view.state.is_awake());
    assert_eq!(f.inventory.lock()["status"], "running");
    assert_eq!(hub.ready_placement_identity(f.agent), Some(original));
    assert!(hub.managed_node(&f.agent.to_hex(), BASE).is_ok());
    assert_eq!(f.backend.node.script().claims.len(), 2, "one reclaim");
    hub.shutdown();
}

#[tokio::test]
async fn repeated_placement_rejects_a_failed_wake_without_dropping_the_slot() {
    let f = restart().await;
    let hub = &f.hub;
    let original = hub.placement_identity(f.agent).unwrap();
    let boot = crate::BootReporter::none();
    assert!(hub.resume_saved_placement(f.agent, &boot).await.is_err());
    assert_eq!(hub.placement_identity(f.agent), Some(original));
    assert!(hub.ready_placement_identity(f.agent).is_none());
    assert!(hub.fleet.view(&f.agent.to_hex()).unwrap().state.is_asleep());
    assert_eq!(f.backend.node.script().claims.len(), 1, "only the launch");
}

#[tokio::test]
async fn repeated_placement_never_wakes_a_recycled_managed_slot() {
    let f = restart_with_wake(true).await;
    let hub = &f.hub;
    let hex = f.agent.to_hex();
    let generation = hub.placement_identity(f.agent).unwrap().1.unwrap();
    hub.placements.lock().allocations.insert(hex, generation);
    f.inventory.lock()["labels"]["aura.generation"] = json!("e".repeat(64));
    hub.fleet.poll().await;
    let boot = crate::BootReporter::none();
    assert!(hub.resume_saved_placement(f.agent, &boot).await.is_err());
    assert_eq!(f.inventory.lock()["status"], "hibernated");
    assert_eq!(f.backend.node.script().claims.len(), 1);
    assert!(hub.is_placed(f.agent));
}

#[tokio::test]
async fn a_checkpoint_waits_for_normal_wake_then_claims_the_original_launch_once() {
    let f = restart().await;
    let hex = f.agent.to_hex();
    let hub = &f.hub;
    assert!(!hub.can_reconnect_checkpoint(f.agent));
    assert!(!hub.placements.lock().allocations.contains_key(&hex));
    let skipped = hub.checkpoint_node(&hex, BASE).await.unwrap_err();
    assert_eq!(skipped.kind, FailKind::Skipped);
    let err = hub
        .checkpoint_work(f.agent, 1, false, BEFORE_SLEEP)
        .await
        .unwrap_err();
    assert_eq!(err.kind, FailKind::Skipped);
    assert_eq!(f.backend.node.script().claims.len(), 1, "only the launch");
    f.inventory.lock()["status"] = json!("running");
    assert_eq!(hub.fleet.poll().await, std::slice::from_ref(&hex));
    assert!(hub.can_reconnect_checkpoint(f.agent));
    assert!(hub.fleet.node_token(&hex).is_none());
    let work = hub.unsaved_work(f.agent, BEFORE_SLEEP).await.unwrap();
    assert!(!work.checked, "an inspection must not claim a node");
    let (first, second) = tokio::join!(
        hub.checkpoint_node(&hex, BASE),
        hub.checkpoint_node(&hex, BASE)
    );
    let node = first.unwrap();
    assert_eq!(node.base(), format!("https://{BASE}.boxd.sh"));
    let token = aura_launch::wire::NodeToken::try_from(node.token().expose().to_owned()).unwrap();
    let claims = f.backend.node.script().claims.clone();
    assert_eq!(claims.len(), 2, "the launch and one API reclaim");
    assert_eq!(claims[1], (BASE.to_owned(), token.hash().to_hex()));
    assert!(second.unwrap().token().expose() == token.reveal());
    assert!(!hub.placements.lock().allocations.contains_key(&hex));
}

#[tokio::test]
async fn selecting_cloud_reclaims_a_running_machine_skipped_at_startup_once() {
    let f = restart().await;
    let hub = &f.hub;
    let hex = f.agent.to_hex();
    let boot = crate::BootReporter::none();
    hub.verify_saved_placement(f.agent, &boot).await.unwrap();
    assert_eq!(f.backend.node.script().claims.len(), 1, "left asleep");
    hub.fleet.detach(&hex);
    f.inventory.lock()["status"] = json!("running");
    for _ in 0..2 {
        hub.verify_saved_placement(f.agent, &boot).await.unwrap();
        assert!(hub.managed_node(&hex, BASE).is_ok());
    }
    assert_eq!(f.backend.node.script().claims.len(), 2, "one reclaim");
    f.inventory.lock()["labels"]["aura.generation"] = json!("e".repeat(64));
    hub.fleet.poll().await;
    assert!(hub.verify_saved_placement(f.agent, &boot).await.is_err());
    assert!(hub.fleet.node_token(&hex).is_none());
    assert!(hub.is_placed(f.agent));
}

#[tokio::test]
async fn a_poll_cannot_copy_a_managed_bearer_to_a_new_domain_or_generation() {
    let f = restart().await;
    let hub = &f.hub;
    let hex = f.agent.to_hex();
    f.inventory.lock()["status"] = json!("running");
    let original = f.inventory.lock().clone();
    for change_domain in [true, false] {
        *f.inventory.lock() = original.clone();
        hub.fleet.poll().await;
        hub.checkpoint_node(&hex, BASE).await.unwrap();
        hub.fleet.poll().await;
        assert!(hub.managed_node(&hex, BASE).is_ok(), "unchanged claim");
        if change_domain {
            f.inventory.lock()["domain"] = json!("another.example.invalid");
        } else {
            f.inventory.lock()["labels"]["aura.generation"] = json!("e".repeat(64));
        }
        hub.fleet.poll().await;
        assert!(hub.fleet.node_token(&hex).is_none());
        assert!(hub.managed_node(&hex, BASE).is_err());
    }
}

#[tokio::test]
async fn an_unverified_inventory_or_recycled_slot_cannot_supply_a_checkpoint_token() {
    let f = restart().await;
    let hub = &f.hub;
    let hex = f.agent.to_hex();
    f.inventory.lock()["status"] = json!("running");
    let original = f.inventory.lock().clone();
    for key in [
        LABEL_AGENT,
        LABEL_OWNER,
        LABEL_ROLE,
        LABEL_INSTALL,
        "aura.generation",
    ] {
        *f.inventory.lock() = original.clone();
        f.inventory.lock()["labels"][key] = json!("wrong");
        hub.fleet.poll().await;
        assert!(!hub.can_reconnect_checkpoint(f.agent), "{key}");
        assert!(hub.checkpoint_node(&hex, BASE).await.is_err());
    }
    // Valid-looking metadata alone is insufficient for a legacy placement.
    *f.inventory.lock() = original.clone();
    f.inventory.lock()["labels"]["aura.generation"] = json!("d".repeat(64));
    hub.fleet.poll().await;
    assert!(hub.checkpoint_node(&hex, BASE).await.is_err());
    // And a recorded generation must agree even if the API would accept it.
    *f.inventory.lock() = original;
    hub.fleet.poll().await;
    hub.placements
        .lock()
        .allocations
        .insert(hex.clone(), "f".repeat(64));
    assert!(!hub.can_reconnect_checkpoint(f.agent));
    assert!(hub.checkpoint_node(&hex, BASE).await.is_err());
    assert_eq!(f.backend.node.script().claims.len(), 1, "only the launch");
    assert!(hub.fleet.node_token(&hex).is_none());
}
