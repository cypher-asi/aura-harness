//! Disposable production-account fixtures. No desktop key or live provider.
use super::{World, HOLDER, OTHER_USER, USER};
use crate::support::call;
use aura_api::cloud_hubs::fake::FakeBoxd;
use axum::http::StatusCode;
use serde_json::json;

const PATH: &str = "/v1/cloud/fleet";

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
