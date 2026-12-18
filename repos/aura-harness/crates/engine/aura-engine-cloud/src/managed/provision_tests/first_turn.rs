//! The first-turn model check (`hub/turn/first_turn/`) on a machine
//! launched in this run, against a stub node's processes API: it runs once
//! and passes, or fails as `MODEL_ACCESS` naming its reason, with the VM
//! kept and checked again on the next turn (a model that does not answer
//! in time: `hub/turn/first_turn/task/tests.rs`). A node fault is the node's
//! error, not `MODEL_ACCESS`. A Gateway model's grant goes only on the
//! trigger.

use super::client::{launched, Launched};
use super::*;
use crate::hub::RemoteEvent;
use crate::hub::CHECKING;
use aura_core_types::AgentId;
use aura_launch::wire::{Code, Next as NextStep, Phase};
use axum::http::StatusCode;

/// Check `model` before a turn on [`AGENT`]'s machine; what it returned
/// and what the turn's stream showed.
async fn check(f: &Launched, model: Option<&str>) -> (CloudResult<()>, Vec<RemoteEvent>) {
    let node = f.hub.node(AGENT).unwrap();
    let (tx, mut rx) = mpsc::channel(16);
    let agent = AgentId::from_hex(AGENT).unwrap();
    let result = f.hub.check_first_turn(&node, agent, model, &tx).await;
    drop(tx);
    let mut shown = Vec::new();
    while let Some(event) = rx.recv().await {
        shown.push(event);
    }
    (result, shown)
}

fn checking() -> Vec<RemoteEvent> {
    vec![RemoteEvent::Status(CHECKING.into())]
}

/// The machine and its launch are as the launch left them.
fn kept(f: &Launched) {
    assert!(f.hub.fleet().view(AGENT).is_some(), "still registered");
    assert_eq!(f.backend.provider.state().vms.len(), 1, "VM kept");
    assert_eq!(f.launch_state(), Some(LaunchState::ReadyServer));
    let seen = f.seen.lock().clone();
    assert!(
        !seen
            .iter()
            .any(|call| call.starts_with("DELETE /v1/cloud/launches")),
        "{seen:?}"
    );
}

fn safe(text: &str) {
    for secret in ["PRIVATE", "Bearer", TOKEN] {
        assert!(!text.contains(secret), "{text}");
    }
}

#[tokio::test]
async fn a_first_turn_that_reaches_the_model_passes_once() {
    let (node, mut calls) = released_probe("success");
    let f = launched(node).await;
    let (result, shown) = check(&f, None).await;
    result.unwrap();
    assert_eq!(shown, checking());
    check_probe_calls(&mut calls);
    let (again, shown) = check(&f, None).await;
    again.unwrap();
    assert!(shown.is_empty(), "checked once");
    assert!(calls.try_recv().is_err(), "no second task");
    kept(&f);
}

#[tokio::test]
async fn a_denied_model_is_model_access_the_vm_is_kept_and_checked_again() {
    let (node, mut calls) = released_probe("failure");
    let f = launched(node).await;
    let (result, shown) = check(&f, None).await;
    let error = result.unwrap_err();
    let CloudError::Launch(failure) = &error else {
        panic!("not a launch failure: {error:?}");
    };
    assert_eq!(failure.phase, Phase::FirstTurn);
    assert_eq!(failure.code, Code::ModelAccess);
    assert_eq!(failure.next, NextStep::SignIn);
    assert!(failure.message.contains("access was denied"), "{error}");
    assert!(failure.message.contains("its VM is kept"), "{error}");
    safe(&format!("{error:?} {error}"));
    assert_eq!(shown, checking());
    check_probe_calls(&mut calls);
    kept(&f);
    // The next turn checks again, and its stream ends with the message.
    let node = f.hub.node(AGENT).unwrap();
    let (tx, mut rx) = mpsc::channel(16);
    let agent = AgentId::from_hex(AGENT).unwrap();
    let ask = crate::hub::TurnAsk::default();
    assert!(!f.hub.passes_first_turn(&node, agent, &ask, &tx).await);
    drop(tx);
    assert_eq!(rx.recv().await, Some(RemoteEvent::Status(CHECKING.into())));
    assert_eq!(
        rx.recv().await,
        Some(RemoteEvent::Failed(error.to_string()))
    );
    assert_eq!(rx.recv().await, None, "no prompt was sent");
    check_probe_calls(&mut calls);
    kept(&f);
}

#[tokio::test]
async fn a_node_fault_is_the_nodes_error_not_model_access() {
    let node = Router::new().route(
        "/v1/processes",
        post(|headers: HeaderMap| async move {
            check_node_auth(&headers);
            (StatusCode::FORBIDDEN, "PRIVATE Bearer fake-zid-token")
        }),
    );
    let f = launched(node).await;
    let (result, _) = check(&f, None).await;
    let error = result.unwrap_err();
    assert!(
        matches!(&error, CloudError::Node { message, .. }
            if message.contains("create") && message.contains("403")),
        "{error:?}"
    );
    safe(&format!("{error:?} {error}"));
    kept(&f);
}

const GRANT: &str = "synthetic.gateway.signature";
const GATEWAY_MODEL: &str = "aura-claude-haiku-4-5";

/// Only the trigger carries the Gateway grant, and the task names the
/// model without it.
async fn check_grant(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_owned();
    if !path.starts_with("/v1/processes") {
        return next.run(req).await;
    }
    let grant = req.headers().get("x-aura-gateway-token");
    assert_eq!(
        grant.map(|h| h.to_str().unwrap()),
        path.ends_with("/trigger").then_some(GRANT)
    );
    if path != "/v1/processes" {
        return next.run(req).await;
    }
    let (parts, body) = req.into_parts();
    let bytes = axum::body::to_bytes(body, 4096).await.unwrap();
    let task: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(task["config"], json!({"model": GATEWAY_MODEL}));
    assert!(!task.to_string().contains(GRANT));
    next.run(axum::http::Request::from_parts(parts, bytes.into()))
        .await
}

/// The `/v1/cloud/vms` `model` action, which stays for model access.
fn model_route() -> Router {
    Router::new().route(
        "/v1/cloud/vms",
        post(|Json(body): Json<Value>| async move {
            assert_eq!(body["action"], "model", "{body}");
            assert_eq!(body["route"], json!({"kind": "gateway"}));
            Json(json!({"token": GRANT, "expires_in": 900}))
        }),
    )
}

#[tokio::test]
async fn a_gateway_models_grant_goes_only_on_the_trigger() {
    let (node, mut calls) = released_probe("success");
    let node = node
        .layer(middleware::from_fn(check_grant))
        .merge(model_route());
    let f = launched(node).await;
    let (result, _) = check(&f, Some(GATEWAY_MODEL)).await;
    result.unwrap();
    check_probe_calls(&mut calls);
    let models = f
        .seen
        .lock()
        .iter()
        .filter(|c| *c == "POST /v1/cloud/vms")
        .count();
    assert_eq!(models, 1);
}
