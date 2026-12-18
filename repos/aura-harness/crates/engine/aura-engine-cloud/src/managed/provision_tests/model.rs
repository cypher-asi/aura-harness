//! The gateway grant of a launched machine on a Gateway model: only the
//! probe's trigger carries it, and an unusable one cancels the launch
//! before the node is asked anything.

use super::*;

const GRANT: &str = "synthetic.gateway.signature";
const MODEL: &str = "aura-claude-haiku-4-5";

async fn check_node(req: Request, next: Next) -> Response {
    let path = req.uri().path();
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
    assert_eq!(task["config"], json!({"model":MODEL}));
    assert!(!task.to_string().contains(GRANT));
    next.run(axum::http::Request::from_parts(parts, bytes.into()))
        .await
}

/// The `/v1/cloud/vms` `model` action, which stays; any other action there
/// fails the test.
fn model_route(grant: &'static str) -> Router {
    Router::new().route(
        "/v1/cloud/vms",
        post(
            move |headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(headers["authorization"], format!("Bearer {TOKEN}"));
                assert_eq!(body["action"], "model", "{body}");
                assert_eq!(body["agent"], AGENT);
                assert_eq!(body["name"], BASE);
                assert!(crate::build_cache::is_sha256(
                    body["generation"].as_str().unwrap()
                ));
                assert_eq!(body["route"], json!({"kind":"gateway"}));
                Json(json!({"token":grant,"expires_in":900}))
            },
        ),
    )
}

async fn setup(grant: &'static str) -> (Fixture, UnboundedReceiver<&'static str>) {
    let (node, trace) = released_probe("success");
    let backend = Arc::new(FakeBackend::default());
    let app = backend
        .router()
        .merge(node)
        .merge(model_route(grant))
        .layer(middleware::from_fn(check_node));
    (serve(backend, app).await, trace)
}

fn gateway_request() -> ProvisionRequest {
    ProvisionRequest {
        model: Some(MODEL.into()),
        ..request()
    }
}

fn model_calls(f: &Fixture) -> usize {
    f.seen()
        .iter()
        .filter(|call| *call == "POST /v1/cloud/vms")
        .count()
}

#[tokio::test]
async fn only_trigger_receives_the_gateway_grant() {
    let (f, mut trace) = setup(GRANT).await;
    let view = f.fleet.provision(gateway_request()).await.unwrap();
    assert_eq!(view.state, VmState::Ready);
    check_probe_calls(&mut trace);
    assert_eq!(model_calls(&f), 1);
}

#[tokio::test]
async fn unusable_grant_cancels_the_unpublished_launch_without_node_requests() {
    let (f, mut trace) = setup("private-invalid").await;
    let err = f.fleet.provision(gateway_request()).await.unwrap_err();
    assert!(!format!("{err:?}").contains("private-invalid"));
    assert_eq!(model_calls(&f), 1);
    assert!(trace.try_recv().is_err());
    for _ in 0..500 {
        if f.backend.provider.state().vms.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(f.backend.provider.state().vms.is_empty(), "cancelled");
    assert_eq!(f.launch_state(), Some(LaunchState::Failed));
    assert!(f.ledger.rows().is_empty());
}
