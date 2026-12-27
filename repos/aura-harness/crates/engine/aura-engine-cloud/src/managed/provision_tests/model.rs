use super::*;
use axum::middleware::{from_fn, Next};

const GRANT: &str = "synthetic.gateway.signature";
const MODEL: &str = "aura-claude-haiku-4-5";

async fn check_node(req: axum::extract::Request, next: Next) -> axum::response::Response {
    let path = req.uri().path();
    let grant = req.headers().get("x-aura-gateway-token");
    assert_eq!(
        grant.map(|h| h.to_str().unwrap()),
        path.ends_with("/trigger").then_some(GRANT)
    );
    check_node_auth(req.headers());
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

fn setup(grant: &'static str) -> (Fixture, UnboundedReceiver<&'static str>) {
    let release = Arc::new(tokio::sync::Notify::new());
    release.notify_one();
    let (node, trace) = probe_stub("success", Arc::default(), release);
    let (tx, calls) = mpsc::unbounded_channel();
    // Only matched process routes use the node token. The anonymous
    // capabilities lookup must reach the legacy API's ordinary 404.
    let app = node.route_layer(from_fn(check_node)).route(
        "/v1/cloud/vms",
        post(
            move |headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(headers["authorization"], "Bearer fleet-token");
                tx.send(body.clone()).unwrap();
                Json(match body["action"].as_str() {
                    Some("select") => super::super::tests::selection(),
                    Some("bootstrap") => {
                        assert!(body.get("plan").is_none());
                        let mut slot = receipt();
                        slot["machines"][0]["labels"]["aura.agent"] = body["agent"].clone();
                        slot
                    }
                    Some("model") => {
                        assert_eq!(
                            body,
                            json!({"action":"model","agent":"b".repeat(64),
                        "name":SLOT,"generation":"c".repeat(64),"route":{"kind":"gateway"}})
                        );
                        json!({"token":grant,"expires_in":900})
                    }
                    Some("cancel") => json!({"machines":[]}),
                    _ => panic!("unexpected request"),
                })
            },
        ),
    );
    let dir = tempfile::tempdir().unwrap();
    let provider = provider(&dir);
    sign_in(&provider, "fleet-token");
    let origin = super::super::fixture::serve(app);
    (with_api(dir, provider, origin, calls, None), trace)
}

fn gateway_request() -> ProvisionRequest {
    ProvisionRequest {
        agent: "b".repeat(64),
        model: Some(MODEL.into()),
        ..request()
    }
}

#[tokio::test]
async fn only_trigger_receives_the_gateway_grant() {
    let (f, mut trace) = setup(GRANT);
    let view = f.fleet.provision(gateway_request()).await.unwrap();
    assert_eq!(view.state, VmState::Ready);
    check_probe_calls(&mut trace);
}

#[tokio::test]
async fn unusable_grant_discards_the_unpublished_slot_without_node_requests() {
    let (mut f, mut trace) = setup("private-invalid");
    let err = f.fleet.provision(gateway_request()).await.unwrap_err();
    assert!(!format!("{err:?}").contains("private-invalid"));
    for expected in ["select", "bootstrap", "model", "cancel"] {
        let call = tokio::time::timeout(Duration::from_secs(5), f.calls.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(call["action"], expected);
    }
    assert!(trace.try_recv().is_err());
    assert!(f.ledger.rows().is_empty());
}
