//! A managed start through `/v1/cloud/launches`: the fleet provisions,
//! probes and publishes a launched machine and records it ready; a failed
//! probe cancels the launch, which cleans the machine and its reservation.

use super::*;
use aura_launch::fake::{FakeBackend, BASE, TOKEN};
use aura_launch::wire::LaunchState;

const AGENT: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn launch_request() -> ProvisionRequest {
    ProvisionRequest {
        agent: AGENT.into(),
        name: BASE.into(),
        owner: "0123abcd".into(),
        ..request()
    }
}

fn bearer_is_a_node_token(headers: &HeaderMap) {
    let value = headers["authorization"].to_str().unwrap();
    let token = value.strip_prefix("Bearer ").unwrap();
    assert!(
        token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()),
        "{value}"
    );
}

/// The node's processes API, as the probe uses it, ending `status`.
fn node(status: &'static str) -> Router {
    Router::new()
        .route(
            "/v1/processes",
            post(
                |headers: HeaderMap, Json(mut body): Json<Value>| async move {
                    bearer_is_a_node_token(&headers);
                    body["id"] = json!(PROCESS);
                    Json(json!({"ok":true, "process":body}))
                },
            ),
        )
        .route(
            &format!("/v1/processes/{PROCESS}/trigger"),
            post(|headers: HeaderMap| async move {
                bearer_is_a_node_token(&headers);
                Json(json!({"ok":true, "run":run("running")}))
            }),
        )
        .route(
            &format!("/v1/processes/{PROCESS}/runs"),
            get(move |headers: HeaderMap| async move {
                bearer_is_a_node_token(&headers);
                Json(json!({"ok":true, "runs":[run(status)]}))
            }),
        )
        .route(
            &format!("/v1/processes/{PROCESS}"),
            delete(|headers: HeaderMap| async move {
                bearer_is_a_node_token(&headers);
                Json(json!({"ok":true}))
            }),
        )
}

async fn launch_fixture(backend: &Arc<FakeBackend>, status: &'static str) -> Fixture {
    let (_tx, calls) = mpsc::unbounded_channel();
    serve_signed(backend.router().merge(node(status)), calls, TOKEN).await
}

#[tokio::test]
async fn a_launched_machine_is_probed_published_and_recorded_ready() {
    let backend = Arc::new(FakeBackend::default());
    let f = launch_fixture(&backend, "success").await;
    let view = f.fleet.provision(launch_request()).await.unwrap();
    assert_eq!(view.state, VmState::Ready);
    assert!(f.fleet.node_token(AGENT).is_some());
    let launch = backend
        .store
        .contents()
        .launches
        .values()
        .next()
        .cloned()
        .unwrap();
    assert_eq!(launch.state, LaunchState::Ready);
    assert_eq!(backend.provider.state().vms.len(), 1);
    assert!(f
        .ledger
        .rows()
        .iter()
        .any(|row| row.1.event == VmEvent::Claimed));
}

#[tokio::test]
async fn a_failed_probe_cancels_the_launch_and_leaves_nothing() {
    let backend = Arc::new(FakeBackend::default());
    let f = launch_fixture(&backend, "failure").await;
    assert!(f.fleet.provision(launch_request()).await.is_err());
    assert!(f.fleet.view(AGENT).is_none());
    for _ in 0..100 {
        if backend.provider.state().vms.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        backend.provider.state().vms.is_empty(),
        "the launch was cancelled"
    );
    assert!(backend.store.contents().rows.is_empty());
    let launch = backend
        .store
        .contents()
        .launches
        .values()
        .next()
        .cloned()
        .unwrap();
    assert_eq!(launch.state, LaunchState::Failed);
}
