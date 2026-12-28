//! A managed start through `/v1/cloud/launches`: the fleet provisions,
//! probes and publishes a launched machine and records it ready; a failed
//! probe cancels the launch, which cleans the machine and its reservation.

mod wake;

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

fn signed(app: Router) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let provider = provider(&dir);
    sign_in(&provider, TOKEN);
    let (_, calls) = mpsc::unbounded_channel();
    with_api(
        dir,
        provider,
        super::super::fixture::serve(app),
        calls,
        None,
    )
}

fn launch_fixture(backend: &Arc<FakeBackend>, status: &'static str) -> Fixture {
    signed(backend.router().merge(node(status)))
}

#[tokio::test]
async fn a_launched_machine_is_probed_published_and_recorded_ready() {
    let backend = Arc::new(FakeBackend::default());
    let f = launch_fixture(&backend, "success");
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
    let f = launch_fixture(&backend, "failure");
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
    Router::new()
        .route(
            "/v1/cloud/vms",
            post(move || {
                let slot = slot.clone();
                async move { Json(slot) }
            }),
        )
        .route(
            "/health",
            get(|headers: HeaderMap| async move {
                assert!(!headers.contains_key("authorization"));
                Json(json!({"status":"ok"}))
            }),
        )
}

/// A managed slot gives the hub no shell (`exec` is refused), so a hub
/// that restarted could not claim the node and never reached its member
/// again. The API claims it; the same path renews a claim that ages.
#[tokio::test]
async fn a_restarted_hub_reaches_a_launched_machine_again_through_the_api() {
    check_restart(signed).await;
}

#[tokio::test]
async fn a_grant_only_hub_can_launch_restart_and_renew_without_desktop_login() {
    check_restart(delegated).await;
}

// The fake router accepts a fixture token. Signature verification runs in
// aura-api's hub_tokens::orchestration suite. Here we require every grant
// request to be pinned to a launch or inventory route and keep ZID empty.
struct LaunchGrant(String);

#[async_trait::async_trait]
impl crate::AgentGrant for LaunchGrant {
    fn origin(&self) -> &str {
        &self.0
    }

    fn owner(&self) -> aura_core_auth::Owner {
        aura_core_auth::Owner::Zid {
            user_id: "test".into(),
        }
    }

    async fn request(
        &self,
        method: reqwest::Method,
        path: &str,
    ) -> CloudResult<reqwest::RequestBuilder> {
        assert!(
            matches!(path, "/v1/cloud/vms" | "/v1/cloud/launches")
                || path.starts_with("/v1/cloud/launches/")
        );
        Ok(reqwest::Client::new()
            .request(method, format!("{}{path}", self.0))
            .header("x-aura-cloud-hub", "1")
            .bearer_auth(TOKEN))
    }
}

fn delegated(app: Router) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let origin = super::super::fixture::serve(app);
    let provider = provider(&dir)
        .with_grant(Arc::new(LaunchGrant(origin.clone())))
        .unwrap();
    let (_, calls) = mpsc::unbounded_channel();
    with_api(dir, provider, origin, calls, None)
}

async fn check_restart(connect: fn(Router) -> Fixture) {
    let backend = Arc::new(FakeBackend::default());
    let first = connect(backend.router().merge(node("success")));
    let machine = first
        .fleet
        .provision(launch_request())
        .await
        .unwrap()
        .machine;
    let old = first.fleet.node_token(AGENT).unwrap();
    // The app stops: the token it held is gone with it.
    drop(first);

    let app = backend.router().merge(fleet_get(&machine));
    let second = connect(app);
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

/// The server can cancel while the probe is running. A successful node
/// task does not authorize publication of a terminal or unknown launch.
#[tokio::test]
async fn neither_a_cancelled_nor_an_unconfirmed_launch_is_published() {
    use axum::{
        extract::Request,
        middleware::{self, Next},
        response::IntoResponse,
    };
    for cancelled in [true, false] {
        let backend = Arc::new(FakeBackend::default());
        let server = Arc::clone(&backend);
        let app = backend
            .router()
            .layer(middleware::from_fn(move |r: Request, n: Next| {
                let server = Arc::clone(&server);
                async move {
                    if !r.uri().path().ends_with("/ready") {
                        return n.run(r).await;
                    }
                    if !cancelled {
                        return StatusCode::BAD_GATEWAY.into_response();
                    }
                    let mut stopped = server
                        .store
                        .contents()
                        .launches
                        .values()
                        .next()
                        .unwrap()
                        .view(None);
                    stopped.state = LaunchState::Failed;
                    stopped.cleanup = aura_launch::wire::CleanupState::Done;
                    axum::Json(stopped).into_response()
                }
            }));
        let f = signed(app.merge(node("success")));
        let err = f.fleet.provision(launch_request()).await.unwrap_err();
        assert!(!err.is_retryable_launch(), "{err}");
        assert!(f.fleet.view(AGENT).is_none());
        assert!(f.ledger.rows().is_empty());
        assert!(backend
            .provider
            .calls_of(aura_launch::fake::Call::Destroy)
            .is_empty());
    }
}

/// Waiting for confirmation used to leave a gap between fleet publication
/// and the caller being able to bind the receipt to cancellation.
#[tokio::test]
async fn dropping_during_ready_tears_down_the_unpublished_claim() {
    use axum::{
        extract::Request,
        middleware::{self, Next},
    };
    let backend = Arc::new(FakeBackend::default());
    let sent = Arc::new(tokio::sync::Notify::new());
    let notify = Arc::clone(&sent);
    let app = backend
        .router()
        .layer(middleware::from_fn(move |r: Request, n: Next| {
            let notify = Arc::clone(&notify);
            async move {
                let waiting = r.uri().path().ends_with("/ready");
                let response = n.run(r).await;
                if waiting {
                    notify.notify_one();
                    std::future::pending::<()>().await;
                }
                response
            }
        }));
    let f = signed(app.merge(node("success")));
    tokio::select! {
        () = sent.notified() => {}
        result = f.fleet.provision(launch_request()) => panic!("unexpected result: {result:?}"),
        () = tokio::time::sleep(Duration::from_secs(5)) => panic!("no ready request"),
    }
    assert!(f.fleet.view(AGENT).is_none());
    assert!(f.ledger.rows().is_empty());
    for _ in 0..100 {
        if backend.store.contents().rows.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(backend.provider.state().vms.is_empty());
    assert!(backend.store.contents().rows.is_empty());
}
