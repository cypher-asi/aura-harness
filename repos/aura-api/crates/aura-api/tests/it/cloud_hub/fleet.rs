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
    let request = json!({"action":"list","name":""});
    let ensure = json!({"action":"ensure","name":"agent-slot"});
    let refused = (
        StatusCode::FORBIDDEN,
        json!({"error": {
            "code":"FLEET_REFUSED",
            "message":"Managed fleet slot unavailable; check server enrollment and permissions."
        }}),
    );
    assert_eq!(world.post_to(OTHER_USER, &ensure, PATH, 0).await, refused);
    assert_eq!(world.post_to(OTHER_USER, &request, PATH, 0).await, refused);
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
        .get_mut("agent-slot")
        .unwrap()
        .shared = true;
    assert_eq!(world.post_to(USER, &request, PATH, 0).await, refused);
    assert_eq!(
        *warnings.0.lock().unwrap(),
        ["enrollment", "upstream_list", "vm_binding"]
            .map(|stage| format!("message=managed fleet list refused stage={stage:?}"))
    );
}

#[tokio::test]
async fn dynamic_list_failure_logs_only_fixed_reason_and_stage() {
    use tracing_subscriber::prelude::*;
    let world =
        World::with_catalog(crate::support::HUB_ORIGIN, false, |hubs| hubs.slots = None).await;
    let warnings = FleetWarnings::default();
    let _guard =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(warnings.clone()));
    let result = world
        .post_to(USER, &json!({"action":"list","name":""}), PATH, 0)
        .await;
    assert_eq!(
        result,
        (
            StatusCode::FORBIDDEN,
            json!({"error": {"code":"FLEET_REFUSED", "message":"Managed fleet slot unavailable; check server enrollment and permissions."}})
        )
    );
    assert!(world.boxd.calls().is_empty());
    assert_eq!(
        *warnings.0.lock().unwrap(),
        [
            r#"message=managed fleet enrollment refused reason="pool_missing""#,
            r#"message=managed fleet list refused stage="enrollment""#
        ]
    );
}

#[tokio::test]
async fn fresh_enrollment_is_required_before_any_boxd_call() {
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
    for slot in ["build-slot", "queue-slot", "coord-slot", "agent-slot"] {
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
    assert_eq!(world.count("CreateVm"), 7);
    assert!(!world.boxd.calls().iter().any(|call| matches!(
        call.as_str(),
        "DestroyVm queue-slot" | "HibernateVm queue-slot"
    )));
    let (_, body) = world
        .post_to(USER, &json!({"action":"list","name":""}), PATH, 0)
        .await;
    assert_eq!(body["machines"].as_array().unwrap().len(), 4);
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

fn bootstrap() -> serde_json::Value {
    json!({"action":"bootstrap","name":"agent-slot","agent":"alice","owner":"sample"})
}

#[tokio::test]
async fn agent_only_boots_once_and_stdin_secrets_never_enter_commands() {
    let world = World::new().await;
    world.boxd.state().claim_reply=Some(json!({"node_id":"agent-slot","port":8080,"sealed":0,"protocol":2,"tools":[],"build":super::build()["build"],"extra":"never return"}).to_string());
    let (status, body) = world.post_to(USER, &bootstrap(), PATH, 0).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["claimed"]["build"], super::build()["build"]);
    assert!(!body.to_string().contains("never return"));
    let cap = "d".repeat(64);
    assert!(!body.to_string().contains(&cap));
    let (retry, _) = world.post_to(USER, &bootstrap(), PATH, 0).await;
    assert_eq!(retry, StatusCode::FORBIDDEN);
    let state = world.boxd.state();
    assert_eq!(state.stdins.len(), 2);
    let (script, header) = &state.stdins[0];
    assert!(script.find("sha256sum").unwrap() < script.find("sudo -n install").unwrap());
    assert!(String::from_utf8_lossy(header).contains(&cap));
    let claim: serde_json::Value = serde_json::from_slice(&state.stdins[1].1).unwrap();
    assert_eq!(claim["role"], "agent");
    assert_eq!(claim["node_token"], body["node_token"]);
    assert_ne!(claim["mesh_token"], body["node_token"]);
    for secret in [
        cap.as_str(),
        claim["node_token"].as_str().unwrap(),
        claim["mesh_token"].as_str().unwrap(),
    ] {
        assert!(!state.calls.iter().any(|call| call.contains(secret)));
    }
}

#[tokio::test]
async fn bootstrap_denies_wrong_scope_hidden_holder_and_unverified_claim() {
    let world = World::new().await;
    for (key, value) in [
        ("agent", "bob"),
        ("owner", "other"),
        ("name", "queue-slot"),
        ("command", "true"),
    ] {
        let mut input = bootstrap();
        input[key] = json!(value);
        assert_eq!(
            world.post_to(USER, &input, PATH, 0).await.0,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        world.post_to(USER, &bootstrap(), PATH, 900).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert!(world.boxd.calls().is_empty());
    let mut holder = FakeBoxd::holder(HOLDER);
    holder.shared = true;
    world.boxd.put_machine(holder);
    assert_eq!(
        world.post_to(USER, &bootstrap(), PATH, 0).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(world.count("CreateVm"), 0);
    world.boxd.put_machine(FakeBoxd::holder(HOLDER));
    world.boxd.state().claim_reply=Some(json!({"node_id":"agent-slot","build":"wrong","protocol":2,"tools":[],"port":8080,"sealed":0}).to_string());
    let (status, body) = world.post_to(USER, &bootstrap(), PATH, 0).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(body.get("node_token").is_none());
    assert_eq!(world.count("DestroyVm"), 0);
}
