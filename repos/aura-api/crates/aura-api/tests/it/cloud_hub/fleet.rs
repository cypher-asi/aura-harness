//! Disposable production-account fixtures. No desktop key or live provider.
use super::{World, HOLDER, OTHER_USER, USER};
use crate::support::call;
use aura_api::cloud_hubs::fake::FakeBoxd;
use axum::http::StatusCode;
use serde_json::json;

const PATH: &str = "/v1/cloud/fleet";

#[derive(Clone, Default)]
struct FleetWarnings(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for FleetWarnings {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        if event.metadata().target() != "aura_api::routes::fleet" {
            return;
        }
        assert_eq!(*event.metadata().level(), tracing::Level::WARN);
        assert!(event.is_root());
        let mut fields = Vec::new();
        event.record(
            &mut |field: &tracing::field::Field, value: &dyn std::fmt::Debug| {
                fields.push(format!("{}={value:?}", field.name()));
            },
        );
        self.0.lock().unwrap().push(fields.join(" "));
    }
}

#[tokio::test]
async fn list_refusal_stages_are_private_and_constant() {
    use aura_api::cloud_hubs::BoxdError;
    use tracing_subscriber::prelude::*;

    let world = World::new().await;
    let warnings = FleetWarnings::default();
    let subscriber = tracing_subscriber::registry().with(warnings.clone());
    let _guard = tracing::subscriber::set_default(subscriber);
    // As `CaptureLog::capture`: a parallel test may have cached a callsite
    // as never interesting while this subscriber was being set.
    tracing::callsite::rebuild_interest_cache();
    let request = json!({"action":"list","name":""});
    let ensure = json!({"action":"ensure","name":"coord-slot"});
    let refused = (
        StatusCode::FORBIDDEN,
        json!({"error": {
            "code":"FLEET_REFUSED",
            "message":"Cloud machine unavailable or access denied."
        }}),
    );
    assert_eq!(world.post_to(OTHER_USER, &ensure, PATH, 0).await, refused);

    assert!(world.boxd.calls().is_empty());
    world.boxd.fail_next(
        "ListVms",
        BoxdError::Unavailable {
            op: "ListVms",
            why: "private upstream detail".into(),
        },
    );
    let (status, body) = world.post_to(USER, &request, PATH, 0).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"]["code"], "CLOUD_HUB_BOXD");
    assert_eq!(
        body["error"]["message"],
        "Fleet inventory temporarily unavailable"
    );
    assert_eq!(
        world.post_to(USER, &ensure, PATH, 0).await.0,
        StatusCode::OK
    );
    world
        .boxd
        .state()
        .machines
        .get_mut("coord-slot")
        .unwrap()
        .shared = true;
    assert_eq!(world.post_to(USER, &request, PATH, 0).await, refused);
    assert_eq!(
        *warnings.0.lock().unwrap(),
        ["upstream_list", "vm_binding"]
            .map(|stage| format!("message=managed fleet list refused stage={stage:?}"))
    );
}

#[tokio::test]
async fn authenticated_empty_inventory_needs_no_catalog_or_grant() {
    let world = World::with_catalog(crate::support::HUB_ORIGIN, false, |hubs| {
        hubs.slots = None;
        hubs.releases = None;
    })
    .await;
    let list = json!({"action":"list","name":""});
    for user in [USER, OTHER_USER] {
        assert_eq!(
            world.post_to(user, &list, PATH, 0).await,
            (StatusCode::OK, json!({"machines":[]}))
        );
    }
    assert_eq!(world.count("CreateVm"), 0);
}

#[tokio::test]
async fn fresh_authentication_is_required_before_any_boxd_call() {
    let world = World::new().await;
    let (status, _, _) = call(&world.app, "POST", PATH, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let request = json!({"action":"ensure","name":"agent-slot"});
    let (status, _) = world.post_to(USER, &request, PATH, 900).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = world.post_to(OTHER_USER, &request, PATH, 0).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    for input in [
        json!({"action":"ensure","name":HOLDER}),
        json!({"action":"ensure","name":"agent-slot","BOXD_API_KEY":"conflicting-local"}),
        json!({"action":"ensure","name":"agent-slot","shared":true}),
    ] {
        let (status, error) = world.post_to(USER, &input, PATH, 0).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(!error.to_string().contains("conflicting-local"));
    }
    assert!(world.boxd.calls().is_empty());
}

#[tokio::test]
async fn managed_slots_respect_the_queue_handoff_hold_before_hub_activation() {
    let world = World::new().await;
    for slot in ["build-slot", "queue-slot", "coord-slot"] {
        for action in ["ensure", "ensure", "hibernate", "wake", "destroy", "ensure"] {
            let (status, body) = world
                .post_to(USER, &json!({"action":action,"name":slot}), PATH, 0)
                .await;
            if slot == "queue-slot" && matches!(action, "hibernate" | "destroy") {
                assert_eq!(status, StatusCode::FORBIDDEN);
                continue;
            }
            assert_eq!(status, StatusCode::OK, "{action}: {body}");
            if action == "ensure" {
                assert_eq!(body["machines"][0]["name"], slot);
                assert_eq!(body["machines"][0]["labels"]["aura.managed"], "fleet-v1");
            }
        }
    }
    assert_eq!(world.count("CreateVm"), 5);
    assert!(!world.boxd.calls().iter().any(|call| matches!(
        call.as_str(),
        "DestroyVm queue-slot" | "HibernateVm queue-slot"
    )));
    let (_, body) = world
        .post_to(USER, &json!({"action":"list","name":""}), PATH, 0)
        .await;
    assert_eq!(body["machines"].as_array().unwrap().len(), 3);
    assert!(!body.to_string().contains(HOLDER));
}

#[tokio::test]
async fn an_existing_unbound_vm_cannot_be_adopted_woken_or_destroyed() {
    let world = World::new().await;
    world.boxd.put_machine(FakeBoxd::holder("queue-slot"));
    for action in ["ensure", "wake", "destroy"] {
        let (status, _) = world
            .post_to(USER, &json!({"action":action,"name":"queue-slot"}), PATH, 0)
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    assert!(world.boxd.calls().iter().all(|c| c.starts_with("GetVm")));
}

#[tokio::test]
async fn static_agent_slot_cannot_create_or_claim_a_machine() {
    let world = World::new().await;
    let ensure = json!({"action":"ensure","name":"agent-slot"});
    assert_eq!(
        world.post_to(USER, &ensure, PATH, 0).await.0,
        StatusCode::FORBIDDEN
    );
    // `bootstrap` is retired: an old client is told to update, even with
    // a stale sign-in.
    for (request, age) in [
        (
            json!({"action":"bootstrap","name":"agent-slot","agent":"alice","owner":"sample"}),
            0,
        ),
        (
            json!({"action":"bootstrap","name":"queue-slot","agent":"alice","owner":"sample"}),
            900,
        ),
    ] {
        let (status, body) = world.post_to(USER, &request, PATH, age).await;
        assert_eq!(status, StatusCode::GONE);
        assert_eq!(body["error"]["code"], "UPDATE_APP");
        assert_eq!(body["error"]["next"], "update_app");
    }
    assert!(world.boxd.calls().is_empty());
}

#[tokio::test]
async fn retired_static_machine_is_cleanup_only_and_tenant_scoped() {
    let world = World::new().await;
    world
        .post_to(
            USER,
            &json!({"action":"ensure","name":"coord-slot"}),
            PATH,
            0,
        )
        .await;
    let mut agent = world.boxd.state().machines["coord-slot"].clone();
    agent.name = "retired-agent".into();
    agent.labels.insert("aura.role".into(), "agent".into());
    world.boxd.put_machine(agent);
    let request = |action: &str| json!({"action":action,"name":"retired-agent"});
    for (user, action) in [(OTHER_USER, "destroy"), (USER, "ensure"), (USER, "wake")] {
        assert_eq!(
            world.post_to(user, &request(action), PATH, 0).await.0,
            StatusCode::FORBIDDEN
        );
    }
    for action in ["get", "hibernate", "destroy"] {
        assert_eq!(
            world.post_to(USER, &request(action), PATH, 0).await.0,
            StatusCode::OK
        );
    }
    assert!(!world.boxd.state().machines.contains_key("retired-agent"));
}
