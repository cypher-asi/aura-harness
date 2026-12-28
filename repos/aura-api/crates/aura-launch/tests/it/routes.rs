//! `/v1/cloud/launches` over HTTP, served by the real router over the
//! fakes: status per `next`, the body shape, request ids, and a launch
//! from start to ready, enroll and cancel.

use aura_launch::fake::{Call, FakeBackend, TOKEN};
use aura_launch::wire::{ErrorBody, LaunchState, LaunchView, NodeToken, StartRequest};
use axum::body::Body;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

struct Api {
    backend: Arc<FakeBackend>,
    token: NodeToken,
}

impl Api {
    fn new() -> Self {
        Self {
            backend: Arc::new(FakeBackend::default()),
            token: NodeToken::from_bytes([3; 32]),
        }
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        signed: bool,
    ) -> (StatusCode, HeaderMap, Value) {
        let mut request = Request::builder().method(method).uri(path);
        if signed {
            request = request.header(header::AUTHORIZATION, format!("Bearer {TOKEN}"));
        }
        let body = body.map_or_else(Body::empty, |value| Body::from(value.to_string()));
        let response = self
            .backend
            .router()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let (status, headers) = (response.status(), response.headers().clone());
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        (status, headers, value)
    }

    fn start_body(&self) -> Value {
        serde_json::to_value(StartRequest {
            protocol: 1,
            agent: "a".repeat(64),
            install: "desktop".into(),
            idempotency_key: "key-1".into(),
            node_token_hash: self.token.hash(),
            plan: None,
        })
        .unwrap()
    }

    fn token_body(&self) -> Value {
        json!({"protocol": 1, "node_token": self.token.reveal()})
    }

    async fn start(&self) -> LaunchView {
        let (status, _, body) = self
            .call(
                Method::POST,
                "/v1/cloud/launches",
                Some(self.start_body()),
                true,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        serde_json::from_value(body).unwrap()
    }

    async fn advance(&self, view: &LaunchView) -> (StatusCode, Value) {
        let path = format!("/v1/cloud/launches/{}/advance", view.id);
        let (status, _, body) = self
            .call(Method::POST, &path, Some(self.token_body()), true)
            .await;
        (status, body)
    }

    async fn launched(&self) -> LaunchView {
        let started = self.start().await;
        for _ in 0..20 {
            let (status, body) = self.advance(&started).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            let view: LaunchView = serde_json::from_value(body).unwrap();
            if view.state == LaunchState::ReadyServer {
                return view;
            }
            self.backend
                .clock
                .advance_secs(view.retry_after.unwrap_or(1));
        }
        panic!("launch {} did not finish", started.id);
    }
}

/// The failure in a body: its fields, with a request id.
fn failure(body: Value) -> aura_launch::wire::LaunchFailure {
    let body: ErrorBody = serde_json::from_value(body).unwrap();
    assert!(body
        .error
        .request_id
        .as_deref()
        .is_some_and(|id| id.starts_with("request-")));
    body.error
}

#[tokio::test]
async fn capabilities_answer_the_protocol_without_a_sign_in() {
    let api = Api::new();
    let (status, _, body) = api
        .call(Method::GET, "/v1/cloud/launches/capabilities", None, false)
        .await;
    assert_eq!(
        (status, body),
        (StatusCode::OK, json!({"launch_protocol": 1, "claim": true}))
    );
}

#[tokio::test]
async fn an_unsigned_request_is_asked_to_sign_in() {
    let api = Api::new();
    let (status, _, body) = api
        .call(
            Method::POST,
            "/v1/cloud/launches",
            Some(api.start_body()),
            false,
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(failure(body).code.as_str(), "SIGN_IN_REQUIRED");
    assert!(api.backend.store.contents().launches.is_empty());
}

#[tokio::test]
async fn a_launch_runs_from_start_to_ready_then_cancels() {
    let api = Api::new();
    let started = api.launched().await;
    let path = format!("/v1/cloud/launches/{}", started.id);
    let ready = json!({"protocol": 1, "commit": "e".repeat(40)});
    let (status, _, body) = api
        .call(Method::POST, &format!("{path}/ready"), Some(ready), true)
        .await;
    assert_eq!(
        (status, body["state"].as_str()),
        (StatusCode::OK, Some("ready"))
    );
    let (status, _, body) = api
        .call(
            Method::POST,
            &format!("{path}/enroll"),
            Some(api.token_body()),
            true,
        )
        .await;
    assert_eq!(
        (status, body["state"].as_str()),
        (StatusCode::OK, Some("ready"))
    );
    assert_eq!(api.backend.provider.state().enrolled.len(), 1);
    let (status, _, body) = api.call(Method::GET, &path, None, true).await;
    assert_eq!(
        (status, body["state"].as_str()),
        (StatusCode::OK, Some("ready"))
    );
    let (status, _, body) = api.call(Method::DELETE, &path, None, true).await;
    assert_eq!(
        (status, body["state"].as_str()),
        (StatusCode::OK, Some("failed"))
    );
    assert!(api.backend.provider.state().vms.is_empty());
    assert_eq!(api.backend.provider.calls_of(Call::Create).len(), 1);
}

impl Api {
    /// A start that is refused: its status, headers and failure.
    async fn refused_start(
        &self,
        body: Value,
    ) -> (StatusCode, HeaderMap, aura_launch::wire::LaunchFailure) {
        let (status, headers, body) = self
            .call(Method::POST, "/v1/cloud/launches", Some(body), true)
            .await;
        (status, headers, failure(body))
    }
}

#[tokio::test]
async fn each_next_action_has_its_status() {
    // contact_support 409: the schema is behind.
    let api = Api::new();
    api.backend.prerequisites().schema = 11;
    let (status, _, refused) = api.refused_start(api.start_body()).await;
    assert_eq!(
        (status, refused.code.as_str()),
        (StatusCode::CONFLICT, "SERVICE_NOT_READY")
    );
    // retry_after 503 with Retry-After: the snapshot is building.
    let api = Api::new();
    api.backend.provider.state().snapshot_ready = false;
    let (status, headers, refused) = api.refused_start(api.start_body()).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(headers[header::RETRY_AFTER], "60");
    assert_eq!(refused.retry_after, Some(60));
    // ask_admin 403: not a writer.
    let api = Api::new();
    api.backend.caller().access = aura_launch::phases::Access::NotWriter;
    let (status, _, refused) = api.refused_start(api.start_body()).await;
    assert_eq!(
        (status, refused.code.as_str()),
        (StatusCode::FORBIDDEN, "ACCESS_DENIED")
    );
    // update_app 410: a body this API does not read.
    let api = Api::new();
    let (status, _, refused) = api.refused_start(json!({"agent": 1})).await;
    assert_eq!(
        (status, refused.code.as_str()),
        (StatusCode::GONE, "REQUEST_INVALID")
    );
}

#[tokio::test]
async fn a_wrong_token_an_unknown_launch_and_a_store_failure_are_told_apart() {
    let api = Api::new();
    let view = api.start().await;
    let path = format!("/v1/cloud/launches/{}/advance", view.id);
    let other = json!({"protocol": 1, "node_token": NodeToken::from_bytes([4; 32]).reveal()});
    let (status, _, body) = api.call(Method::POST, &path, Some(other), true).await;
    let refused = failure(body);
    assert_eq!(
        (status, refused.code.as_str()),
        (StatusCode::FORBIDDEN, "NODE_TOKEN_MISMATCH")
    );
    assert_eq!(refused.launch, Some(view.id));
    let unknown = format!("/v1/cloud/launches/{}", uuid::Uuid::nil());
    let (status, _, body) = api.call(Method::GET, &unknown, None, true).await;
    assert_eq!(
        (status, failure(body).code.as_str()),
        (StatusCode::NOT_FOUND, "LAUNCH_NOT_FOUND")
    );
    api.backend.store.fail("get", 1);
    let (status, body) = api.advance(&view).await;
    assert_eq!(
        (status, failure(body).code.as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, "SERVICE_NOT_READY")
    );
}

/// A client that restarted holds neither the launch's id nor its token:
/// it claims the node again by the member, with a token of its own.
#[tokio::test]
async fn a_ready_machines_node_is_claimed_again_by_its_member() {
    let api = Api::new();
    let started = api.launched().await;
    let fresh = NodeToken::from_bytes([8; 32]);
    let claim =
        |agent: String| json!({"protocol": 1, "agent": agent, "node_token": fresh.reveal()});
    let path = "/v1/cloud/launches/claim";

    let (status, _, _) = api
        .call(Method::POST, path, Some(claim("a".repeat(64))), false)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "only a signed-in owner");
    let (status, _, body) = api
        .call(Method::POST, path, Some(claim("b".repeat(64))), true)
        .await;
    assert_eq!(
        (status, failure(body).code.as_str()),
        (StatusCode::NOT_FOUND, "LAUNCH_NOT_FOUND"),
        "a member with no launch"
    );
    let (status, _, body) = api
        .call(Method::POST, path, Some(claim("nope".into())), true)
        .await;
    assert_eq!(failure(body).code.as_str(), "REQUEST_INVALID", "{status}");
    assert_eq!(api.backend.node.script().claims.len(), 1);

    let (status, _, body) = api
        .call(Method::POST, path, Some(claim("a".repeat(64))), true)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!body.to_string().contains(&fresh.reveal()), "never echoed");
    let view: LaunchView = serde_json::from_value(body).unwrap();
    assert_eq!(view.id, started.id);
    let machine = view.machine.expect("the launch's machine");
    assert!(machine.node.is_some() && machine.domain.is_some());
    let claims = api.backend.node.script().claims.clone();
    assert_eq!(claims.len(), 2);
    assert_eq!(claims[1], (machine.name, fresh.hash().to_hex()));
}

async fn interrupt_wake(api: &Api, placed: &LaunchView) {
    let path = format!("/v1/cloud/launches/{}", placed.id);
    for (step, state) in [
        ("ready", "ready"),
        ("sleep", "sleeping"),
        ("wake", "pending"),
    ] {
        let request = json!({"protocol": 1, "commit": "e".repeat(40)});
        let (status, _, body) = api
            .call(Method::POST, &format!("{path}/{step}"), Some(request), true)
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["state"], state);
    }
}

#[tokio::test(start_paused = true)]
async fn a_restarted_hub_can_finish_an_interrupted_wake_only_for_its_healthy_generation() {
    let api = Api::new();
    let placed = api.launched().await;
    let generation = &placed.machine.as_ref().unwrap().labels["aura.generation"];
    interrupt_wake(&api, &placed).await;
    // The client has lost the token needed for advance. It still knows the VM.
    let fresh = NodeToken::from_bytes([8; 32]);
    let mut claim = json!({"protocol": 1, "agent": "a".repeat(64), "node_token": fresh.reveal()});
    let renew = |body| api.call(Method::POST, "/v1/cloud/launches/claim", Some(body), true);
    let (status, _, _) = renew(claim.clone()).await;
    assert_ne!(status, StatusCode::OK);
    claim["expected_generation"] = json!("0".repeat(64));
    let (_, _, body) = renew(claim.clone()).await;
    assert_eq!(failure(body).code.as_str(), "SLOT_CONFLICT");
    claim["expected_generation"] = json!(generation);
    // An outage that lasts the entire readiness window must leave the
    // pending wake and the original credentials intact.
    let running = std::mem::take(&mut api.backend.node.script().running);
    let (_, _, body) = renew(claim.clone()).await;
    assert_eq!(failure(body).code.as_str(), "NODE_UNREACHABLE");
    assert_eq!(api.backend.node.script().claims.len(), 1);
    assert_eq!(
        api.backend.store.contents().launches[&placed.id].state,
        LaunchState::Pending
    );

    // A single missed health probe after recovery is absorbed by the
    // same HTTP request. Only the eventual claim can rotate a token.
    api.backend.node.script().running = running;
    api.backend
        .provider
        .fail(Call::Health, aura_launch::fake::FakeFault::Timeout, 1);
    let probes = api.backend.provider.calls_of(Call::Health).len();
    let (status, _, body) = renew(claim).await;
    assert_eq!(
        api.backend.provider.calls_of(Call::Health).len(),
        probes + 2
    );
    assert_eq!(status, StatusCode::OK, "{body}");
    let recovered: LaunchView = serde_json::from_value(body).unwrap();
    assert_eq!(recovered.id, placed.id);
    assert_eq!(recovered.state, LaunchState::Ready);
    assert_eq!(
        api.backend.store.contents().launches[&placed.id].state,
        LaunchState::Ready
    );
    assert_eq!(api.backend.node.script().claims.len(), 2);
    assert_eq!(api.backend.provider.calls_of(Call::Create).len(), 1);
    assert_eq!(api.backend.provider.calls_of(Call::Start).len(), 1);
    assert!(api.backend.provider.calls_of(Call::Destroy).is_empty());
}
