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

/// The fleet API's answer about the launched machine, as a restarted hub
/// reads it when it takes the machine back.
fn fleet_get(machine: &crate::MachineInfo) -> Router {
    let slot = json!({"machines": [{
        "name": machine.name, "labels": machine.labels, "domain": machine.domain,
        "region": "test", "status": "running",
    }]});
    Router::new().route(
        "/v1/cloud/vms",
        post(move || {
            let slot = slot.clone();
            async move { Json(slot) }
        }),
    )
}

/// A managed slot gives the hub no shell (`exec` is refused), so a hub
/// that restarted could not claim the node and never reached its member
/// again. The API claims it; the same path renews a claim that ages.
#[tokio::test]
async fn a_restarted_hub_reaches_a_launched_machine_again_through_the_api() {
    let backend = Arc::new(FakeBackend::default());
    let first = launch_fixture(&backend, "success").await;
    let machine = first
        .fleet
        .provision(launch_request())
        .await
        .unwrap()
        .machine;
    let old = first.fleet.node_token(AGENT).unwrap();
    // The app stops: the token it held is gone with it.
    drop(first);

    let (_tx, calls) = mpsc::unbounded_channel();
    let app = backend.router().merge(fleet_get(&machine));
    let second = serve_signed(app, calls, TOKEN).await;
    let owner = ("0123abcd", vec![]);
    second
        .fleet
        .adopt(AGENT, "0://terminal/test", "project", BASE, owner, None)
        .await
        .unwrap();
    assert!(second.fleet.node_token(AGENT).is_none());

    let awake = second.fleet.ensure_awake(AGENT).await.unwrap();
    assert_eq!(awake.state, VmState::Ready);
    let new = second.fleet.node_token(AGENT).unwrap();
    assert_ne!(new.expose(), old.expose());
    let held = |token: &aura_config::BoxdToken| {
        let token = aura_launch::wire::NodeToken::try_from(token.expose().to_owned()).unwrap();
        token.hash().to_hex()
    };
    let claims = backend.node.script().claims.clone();
    assert_eq!(claims.len(), 2, "the launch's claim, then this one");
    assert_eq!(claims[1], (BASE.to_owned(), held(&new)));
    assert!(second.fleet.node_offers(AGENT, "git_ship"));
    let claimed = |f: &Fixture| {
        let rows = f.ledger.rows();
        rows.iter()
            .filter(|row| row.1.event == VmEvent::Claimed)
            .count()
    };
    assert_eq!(claimed(&second), 1);

    // A claim that aged is renewed the same way.
    second.fleet.claim(AGENT, &[]).await.unwrap();
    let renewed = second.fleet.node_token(AGENT).unwrap();
    let claims = backend.node.script().claims.clone();
    assert_eq!(claims.len(), 3);
    assert_eq!(claims[2].1, held(&renewed));
    // A slot holds one agent: none is sealed there.
    assert!(second.fleet.claim(AGENT, &["other".into()]).await.is_err());
    assert_eq!(backend.node.script().claims.len(), 3);
}
