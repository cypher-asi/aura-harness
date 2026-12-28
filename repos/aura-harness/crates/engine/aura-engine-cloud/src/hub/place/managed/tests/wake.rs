//! Model selection on the first turn after a managed machine wakes.
use super::*;
use crate::fleet::{MemoryLedger, VmFleet, VmState};
use crate::managed::fixture::{launch_provider, serve};
use crate::managed::model::REVISION;
use crate::provider::ManagedBootstrap;
use aura_launch::fake::FakeBackend;
use axum::routing::get;
use parking_lot::Mutex;
use serde_json::Value;

const MODEL: &str = "aura-claude-opus-4-7";

struct Sleeping {
    hub: Arc<CloudHub>,
    agent: AgentId,
    backend: Arc<FakeBackend>,
    inventory: Arc<Mutex<Value>>,
    selections: UnboundedReceiver<Value>,
    _dir: tempfile::TempDir,
}

fn routes(
    inventory: Arc<Mutex<Value>>,
    backend: Arc<FakeBackend>,
    claims_before_selection: usize,
) -> (Router, UnboundedReceiver<Value>) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let router = backend.router().route(
        "/v1/cloud/vms",
        post(move |Json(body): Json<Value>| async move {
            let mut machine = inventory.lock();
            assert_eq!(body["name"], machine["name"]);
            match body["action"].as_str() {
                Some("get") => {
                    if machine["status"] == "running" {
                        assert_eq!(backend.node.script().claims.len(), claims_before_selection);
                    }
                    Json(json!({"machines":[machine.clone()]}))
                }
                Some("wake") => {
                    machine["status"] = json!("running");
                    Json(json!({"machines":[]}))
                }
                Some("model") => {
                    assert_eq!(backend.node.script().claims.len(), claims_before_selection);
                    tx.send(body["route"].clone()).unwrap();
                    Json(json!({"revision":5, "token":"only.gateway.grant", "expires_in":600}))
                }
                _ => panic!("unexpected fleet request"),
            }
        }),
    );
    (router, rx)
}

async fn launch(
    backend: &Arc<FakeBackend>,
    dir: &tempfile::TempDir,
    hex: &str,
    owner: &str,
) -> crate::MachineInfo {
    let original = launch_provider(dir, backend.router());
    let name = original.account_base().unwrap();
    backend.caller().owner = owner.into();
    backend.caller().machine_base.clone_from(&name);
    let slot = original
        .bootstrap(&name, hex, owner, "desktop", None)
        .await
        .unwrap();
    original.ready(&slot.machine).await.unwrap();
    slot.machine
}

async fn sleeping() -> Sleeping {
    sleeping_with_claims(2).await
}

async fn sleeping_with_claims(claims_before_selection: usize) -> Sleeping {
    let (mut hub, _, dir) = crate::hub::tests::hub();
    let backend = Arc::new(FakeBackend::default());
    let agent = AgentId::new([8; 32]);
    let hex = agent.to_hex();
    let owner = names::owner_tag(&aura_core_auth::Owner::Zid {
        user_id: "test".into(),
    });
    let slot = launch(&backend, &dir, &hex, &owner).await;
    let name = slot.name;
    let inventory = Arc::new(Mutex::new(json!({
        "name":name, "domain":slot.domain, "labels":slot.labels,
        "region":"test", "status":"hibernated"
    })));
    let (app, selections) = routes(inventory.clone(), backend.clone(), claims_before_selection);
    let mut provider = launch_provider(&dir, app);
    provider.health_origin = Some(serve(
        Router::new().route("/health", get(|| async { Json(json!({"status":"ok"})) })),
    ));
    let provider = Arc::new(provider);
    let cloud = Arc::get_mut(&mut hub).unwrap();
    cloud.fleet = Arc::new(VmFleet::new(
        provider.clone(),
        Arc::new(MemoryLedger::default()),
        cloud.fleet.settings().clone(),
    ));
    cloud.managed = Some(provider);
    cloud
        .fleet
        .adopt(&hex, "0://test", "p1", &name, (&owner, vec![]), None)
        .await
        .unwrap();
    // Another client made a selection after adoption. The launch receipt
    // still has the initial labels, while inventory carries the new revision.
    {
        let mut provider = backend.provider.state();
        let live = provider.vms.get_mut(&name).unwrap();
        live.labels.insert(REVISION.into(), "4".into());
    }
    inventory.lock()["labels"][REVISION] = json!("4");
    Sleeping {
        hub,
        agent,
        backend,
        inventory,
        selections,
        _dir: dir,
    }
}

#[tokio::test]
async fn a_missing_receipt_requires_a_new_claim_before_the_next_turn_selects_a_model() {
    // Check the next turn both with and without a pending task, and after
    // the task drops the guard that previously promoted the node to Ready.
    for (reserved, released) in [(false, false), (true, false), (true, true)] {
        let mut f = sleeping_with_claims(3).await;
        let hex = f.agent.to_hex();
        let fleet = &f.hub.fleet;
        f.backend.node.script().answer = Some(None);
        let error = f.hub.managed_model_token(f.agent, MODEL).await.unwrap_err();
        assert!(
            matches!(error, CloudError::Launch(e) if e.code == aura_launch::wire::Code::ClaimRejected)
        );
        assert_eq!(fleet.view(&hex).unwrap().state, VmState::Claiming);
        assert_eq!(f.backend.node.script().claims.len(), 2);
        assert!(fleet.node_token(&hex).is_none());
        assert!(f.selections.is_empty());

        let mut work = reserved.then(|| fleet.begin_work(&hex));
        if released {
            drop(work.take());
        }
        assert_eq!(fleet.view(&hex).unwrap().state, VmState::Claiming);
        f.backend.node.script().answer = None;
        let (_, authorized) = f.hub.managed_model_token(f.agent, MODEL).await.unwrap();
        assert_eq!(authorized, 5);
        assert_eq!(f.backend.node.script().claims.len(), 3);
        assert!(fleet.node_token(&hex).is_some());
        assert_eq!(f.selections.try_recv().unwrap()["revision"], 4);
        assert!(f.selections.is_empty());
        if work.is_some() {
            assert_eq!(fleet.view(&hex).unwrap().state, VmState::Busy);
        }
        drop(work);
        assert_eq!(fleet.view(&hex).unwrap().state, VmState::Ready);
        f.hub.shutdown();
    }
}

#[tokio::test]
async fn a_poll_that_invalidates_the_claim_during_selection_discards_the_grant() {
    let f = sleeping().await;
    let hex = f.agent.to_hex();
    let fleet = Arc::clone(&f.hub.fleet);
    let awake = fleet.ensure_awake(&hex).await.unwrap();
    let work = fleet.begin_work(&hex);
    let inventory = Arc::clone(&f.inventory);
    let app = Router::new().route(
        "/v1/cloud/vms",
        post(move |Json(body): Json<Value>| async move {
            assert_eq!(body["action"], "model");
            // The slot still reports running at revision 4, but its node
            // changed. A valid answer for the old node is no longer usable.
            inventory.lock()["labels"]["aura.build"] = json!("f".repeat(16));
            fleet.poll().await;
            Json(json!({"revision":5, "token":"old.gateway.grant", "expires_in":600}))
        }),
    );
    let dir = tempfile::tempdir().unwrap();
    let provider = launch_provider(&dir, app);
    let owner = provider.model_owner(&awake).unwrap();
    let result = f.hub.authorize_awake(&provider, &owner, awake, None).await;
    assert!(matches!(result, Err(CloudError::ManagedModel(_))));
    assert!(f.hub.fleet.node_token(&hex).is_none());
    drop(work);
    assert_eq!(f.hub.fleet.view(&hex).unwrap().state, VmState::Claiming);
    assert_eq!(
        revision(&f.hub.fleet.view(&hex).unwrap().machine).unwrap(),
        4
    );
    f.hub.shutdown();
}

#[tokio::test]
async fn first_turn_selects_once_at_the_live_revision_after_claim() {
    for wake_first in [true, false] {
        let mut f = sleeping().await;
        if wake_first {
            let view = f.hub.fleet.ensure_awake(&f.agent.to_hex()).await.unwrap();
            assert_eq!(revision(&view.machine).unwrap(), 4);
            assert!(f.selections.is_empty());
        }
        let (token, authorized) = f.hub.managed_model_token(f.agent, MODEL).await.unwrap();
        assert_eq!(token.unwrap().expose(), "only.gateway.grant");
        assert_eq!(authorized, 5);
        assert_eq!(
            f.selections.try_recv().unwrap(),
            json!({"kind":"select", "revision":4, "plan":null})
        );
        assert!(f.selections.is_empty());
        assert_eq!(f.backend.node.script().claims.len(), 2);
        f.hub.shutdown();
    }
}

#[tokio::test]
async fn inventory_from_a_reused_slot_cannot_advance_selection_or_receive_a_grant() {
    for key in ["aura.generation", "aura.build", "aura.owner", "aura.agent"] {
        let f = sleeping().await;
        f.inventory.lock()["labels"][key] = json!("f".repeat(64));
        assert!(f.hub.managed_model_token(f.agent, MODEL).await.is_err());
        let view = f.hub.fleet.view(&f.agent.to_hex()).unwrap();
        assert_eq!(revision(&view.machine).unwrap(), 0);
        assert!(f.hub.fleet.node_token(&f.agent.to_hex()).is_none());
        assert!(f.selections.is_empty());
        assert_eq!(f.backend.node.script().claims.len(), 2);
        f.hub.shutdown();
    }
}

#[tokio::test]
async fn a_concurrent_selection_is_not_the_revision_of_the_waiting_wake() {
    let f = sleeping().await;
    let hex = f.agent.to_hex();
    let fleet = &f.hub.fleet;
    let before = fleet.view(&hex).unwrap();
    let awake = fleet.ensure_awake(&hex).await.unwrap();
    assert!(fleet.record_model_revision(&awake, 5));
    assert_eq!(fleet.wake_for_model(&before).await.unwrap(), 0);
    assert_eq!(revision(&fleet.view(&hex).unwrap().machine).unwrap(), 5);
    assert!(f.selections.is_empty());
    assert_eq!(f.backend.node.script().claims.len(), 2);
    f.hub.shutdown();
}

#[tokio::test]
async fn a_delayed_inventory_reply_cannot_rewind_the_model_revision() {
    let f = sleeping().await;
    let fleet = &f.hub.fleet;
    let hex = f.agent.to_hex();
    fleet.poll().await;
    assert_eq!(revision(&fleet.view(&hex).unwrap().machine).unwrap(), 4);
    f.inventory.lock()["labels"][REVISION] = json!("2");
    let wake = fleet.ensure_awake(&hex).await.unwrap();
    assert_eq!(revision(&wake.machine).unwrap(), 4);
    assert!(f.selections.is_empty());
    assert_eq!(f.backend.node.script().claims.len(), 2);
    f.hub.shutdown();
}
