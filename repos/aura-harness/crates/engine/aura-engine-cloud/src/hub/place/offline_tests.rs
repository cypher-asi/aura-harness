//! Return to Cloud after the user chose the saved local copy.
use super::*;
use crate::hub::tests::{adopt_machine_info, hub, local_machine, request_in};
use crate::managed::{fixture, runner_fixture};
use crate::{BootEvent, StageState};
use aura_core_auth::Owner;
use aura_core_types::AgentId;
use axum::{http::StatusCode, routing::post, Json, Router};
use serde_json::{json, Value};

const LEGACY: &str = "aura-sc01-0101";
const CHILD: AgentId = AgentId::new([2; 32]);

fn managed(hub: &mut Arc<CloudHub>, dir: &tempfile::TempDir, status: StatusCode, machines: Value) {
    let routes = Router::new().route(
        "/v1/cloud/fleet",
        post(move |Json(body): Json<Value>| async move {
            assert_eq!(body, json!({"action":"list", "name":""}));
            (status, Json(json!({"machines":machines})))
        }),
    );
    let provider = runner_fixture(dir, &fixture::serve(routes));
    Arc::get_mut(hub).unwrap().managed = Some(Arc::new(provider));
}

async fn handback(
    hub: &CloudHub,
    fake: &crate::FakeProvider,
    request: &PlaceRequest,
) -> MachineView {
    let agent = request.agent;
    let hex = agent.to_hex();
    adopt_machine_info(
        hub,
        fake,
        (agent, &request.project_dir, None),
        local_machine(LEGACY, "legacy.invalid"),
    )
    .await;
    let view = hub.fleet.view(&hex).unwrap();
    {
        let mut placements = hub.placements.lock();
        let old = placements.agents.get_mut(&hex).unwrap();
        old.owner = Some(request.owner.clone());
        old.children.push(CHILD.to_hex());
    }
    hub.use_local_copy(agent).await.unwrap();
    view
}

fn conflicts(hex: &str) -> [Value; 2] {
    let machine = |name, labels: Value| {
        json!({
            "name":name, "labels":labels, "status":"hibernated", "region":"test", "domain":"old.invalid"
        })
    };
    [
        machine(LEGACY, json!({})),
        machine("renamed", json!({"aura.agent":hex})),
    ]
}

type Events = tokio::sync::mpsc::UnboundedReceiver<BootEvent>;

fn check_wait(events: &mut Events) {
    assert!(matches!(events.try_recv(), Ok(BootEvent::Fact { key, .. }) if key == "agent"));
    assert!(
        matches!(events.try_recv(), Ok(BootEvent::Plan(plan)) if plan.first() == Some(&BootStage::CheckPlacement))
    );
    assert!(matches!(
        events.try_recv(),
        Ok(BootEvent::Stage {
            stage: BootStage::CheckPlacement,
            state: StageState::Started
        })
    ));
    assert!(matches!(
        events.try_recv(),
        Ok(BootEvent::Waiting {
            stage: BootStage::CheckPlacement,
            what: Some(_),
            ..
        })
    ));
}

fn check_complete(events: &mut Events) {
    assert!(matches!(
        events.try_recv(),
        Ok(BootEvent::Waiting {
            stage: BootStage::CheckPlacement,
            what: None,
            ..
        })
    ));
    assert!(matches!(
        events.try_recv(),
        Ok(BootEvent::Stage {
            stage: BootStage::CheckPlacement,
            state: StageState::Done { .. }
        })
    ));
}

#[tokio::test]
async fn offline_return_reports_the_wait_and_reads_one_complete_inventory() {
    let (mut hub, fake, dir) = hub();
    let request = PlaceRequest {
        owner: Owner::Zid {
            user_id: "test".into(),
        },
        model: Some(String::new()), // Stop right after checking the placement.
        ..request_in(dir.path())
    };
    handback(&hub, &fake, &request).await;
    let (sent, mut calls) = tokio::sync::mpsc::unbounded_channel();
    let pause = Arc::new(tokio::sync::Notify::new());
    let wait = pause.clone();
    let routes = Router::new().route(
        "/v1/cloud/fleet",
        post(move |Json(body): Json<Value>| async move {
            sent.send(body).unwrap();
            wait.notified().await;
            Json(json!({"machines":[]}))
        }),
    );
    let provider = runner_fixture(&dir, &fixture::serve(routes));
    Arc::get_mut(&mut hub).unwrap().managed = Some(Arc::new(provider));
    let (boot, mut events) = BootReporter::channel();
    let placing = hub.place(request, &boot);
    tokio::pin!(placing);
    tokio::select! {
        result = &mut placing => panic!("placement ended before the inventory: {result:?}"),
        call = calls.recv() => assert_eq!(call, Some(json!({"action":"list","name":""}))),
    }
    check_wait(&mut events);
    assert!(events.is_empty());
    pause.notify_one();
    tokio::select! {
        result = &mut placing => assert!(matches!(result, Err(CloudError::Auth(_)))),
        call = calls.recv() => panic!("duplicate inventory request: {call:?}"),
    }
    check_complete(&mut events);
    assert!(calls.is_empty());
    assert!(fake.calls_matching("List(").is_empty());
}

#[tokio::test]
async fn offline_return_requires_a_matching_move_and_confirmed_absence() {
    let (mut hub, fake, dir) = hub();
    let mut request = request_in(dir.path());
    let agent = request.agent;
    let hex = agent.to_hex();
    request.owner = Owner::Zid {
        user_id: "test".into(),
    };
    handback(&hub, &fake, &request).await;
    for slot in conflicts(&hex) {
        managed(&mut hub, &dir, StatusCode::OK, json!([slot]));
        let result = hub.place(request.clone(), &BootReporter::none()).await;
        assert!(
            matches!(result, Err(CloudError::AlreadyHasMachine { machine, .. }) if machine == slot["name"])
        );
    }
    for status in [StatusCode::FORBIDDEN, StatusCode::SERVICE_UNAVAILABLE] {
        managed(&mut hub, &dir, status, json!([]));
        assert!(hub.check_new_placement(&request, &hex).await.is_err());
    }
    managed(&mut hub, &dir, StatusCode::OK, json!([]));
    for changed in [
        PlaceRequest {
            clean: true,
            ..request.clone()
        },
        PlaceRequest {
            owner: Owner::Local,
            ..request.clone()
        },
        PlaceRequest {
            project_id: "other".into(),
            ..request.clone()
        },
        PlaceRequest {
            agent_zns: "0://different".into(),
            ..request.clone()
        },
    ] {
        assert!(hub.check_new_placement(&changed, &hex).await.is_err());
    }
    hub.check_new_placement(&request, &hex).await.unwrap();
    // A failed seed or cancelled move must leave the saved handback intact.
    assert_eq!(hub.offline_machines(agent)[0].name, LEGACY);
    assert!(hub.fallback_token(agent).is_cancelled());
    assert!(fake.calls_matching("Create").is_empty());
    assert!(fake.calls_matching("Destroy").is_empty());
}

#[tokio::test]
async fn offline_return_needs_the_original_signed_in_account() {
    let (mut hub, fake, dir) = hub();
    let mut request = request_in(dir.path());
    let hex = request.agent.to_hex();
    handback(&hub, &fake, &request).await;
    managed(&mut hub, &dir, StatusCode::OK, json!([]));
    for owner in [
        None,
        Some(Owner::Zid {
            user_id: "other".into(),
        }),
    ] {
        request.owner = owner.clone().unwrap_or(Owner::Local);
        hub.placements.lock().offline.get_mut(&hex).unwrap().owner = owner;
        assert!(matches!(
            hub.check_new_placement(&request, &hex).await,
            Err(CloudError::Auth(_))
        ));
    }
}

#[tokio::test]
async fn offline_return_clears_the_old_fence_only_on_durable_placement() {
    let (hub, fake, dir) = hub();
    let request = request_in(dir.path());
    let agent = request.agent;
    let hex = agent.to_hex();
    let old_token = hub.fallback_token(agent);
    let mut view = handback(&hub, &fake, &request).await;
    let child = PlaceRequest {
        agent: CHILD,
        ..request.clone()
    };
    assert!(hub.offline_handback(&child).is_err());
    assert!(hub.check_new_placement(&request, &hex).await.is_err());
    fake.refuse("GetVm");
    assert!(hub.check_new_placement(&request, &hex).await.is_err());
    fake.allow("GetVm");
    crate::VmProvider::destroy(&fake, LEGACY).await.unwrap();
    hub.check_new_placement(&request, &hex).await.unwrap();

    view.machine.name = "new-machine".into();
    let placed = placed_agent(&request, &view, "aura/fresh".into(), None);
    let commit = || hub.commit_placement(&hex, &placed, &view, names::owner_tag(&request.owner));
    let blocked = hub.home.join("placements.json.tmp");
    std::fs::create_dir(&blocked).unwrap();
    assert!(commit().is_err());
    assert_eq!(hub.offline_machines(agent)[0].name, LEGACY);
    assert!(hub.fallback_token(agent).is_cancelled());
    std::fs::remove_dir(blocked).unwrap();
    commit().unwrap();

    assert!(old_token.is_cancelled());
    assert!(!hub.fallback_token(agent).is_cancelled());
    assert!(hub.fallback_token(CHILD).is_cancelled());
    assert!(hub.machine_root(CHILD).is_none());
    assert!(hub.offline_handback(&child).unwrap().is_none());
    assert!(hub.offline_machines(agent).is_empty());
    let saved: crate::hub::PlacementFile =
        serde_json::from_slice(&std::fs::read(hub.home.join("placements.json")).unwrap()).unwrap();
    assert!(saved.offline.is_empty());
    assert_eq!(saved.agents[&hex].machine, "new-machine");
    hub.shutdown();
}
