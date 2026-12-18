//! Managed starts through the fleet against `aura-launch`'s fake API and a
//! stub node, served in process: what is published, when, and what a
//! failed or abandoned start cleans up. Every request is recorded, so a
//! test can check that no `/v1/cloud/vms` launch request is made.

mod cancellation;
mod client;
mod first_turn;
mod launch;

use super::tests::{provider, sign_in};
use super::*;
use crate::fleet::{FleetSettings, MemoryLedger, ProvisionRequest, VmFleet, VmState};
use aura_core_types::VmEvent;
use aura_launch::fake::{FakeBackend, BASE, TOKEN};
use aura_launch::wire::LaunchState;
use axum::{
    extract::Request,
    http::HeaderMap,
    middleware::{self, Next},
    response::Response,
    routing::{delete, get, post},
    Json, Router,
};
use serde_json::{json, Value};
use tokio::sync::mpsc::{self, UnboundedReceiver};

const AGENT: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const OWNER: &str = "0123abcd";

fn request() -> ProvisionRequest {
    ProvisionRequest {
        agent: AGENT.into(),
        agent_zns: "0://terminal/test".into(),
        code: None,
        project: "project".into(),
        name: BASE.into(),
        owner: OWNER.into(),
        model: None,
        origin: MachineOrigin::Fresh,
        seal: vec![],
        secrets: vec![],
        plans: vec![],
        vault_env: vec![],
        repo_secret: None,
        git: None,
        update_to: None,
    }
}

/// Every request the fake API and node received, as `METHOD path`.
type Seen = Arc<parking_lot::Mutex<Vec<String>>>;

struct Fixture {
    fleet: VmFleet,
    ledger: Arc<MemoryLedger>,
    backend: Arc<FakeBackend>,
    seen: Seen,
    server: tokio::task::JoinHandle<()>,
    _dir: tempfile::TempDir,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Fixture {
    fn seen(&self) -> Vec<String> {
        self.seen.lock().clone()
    }

    fn launch_state(&self) -> Option<LaunchState> {
        let contents = self.backend.store.contents();
        contents.launches.values().last().map(|launch| launch.state)
    }

    /// The start left nothing: no machine, reservation, fleet entry or
    /// ledger row, its launch cancelled, and no old-path request made.
    async fn discarded(&self) {
        for _ in 0..500 {
            if self.backend.provider.state().vms.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(self.backend.provider.state().vms.is_empty(), "cancelled");
        assert!(self.backend.store.contents().rows.is_empty());
        assert_eq!(self.launch_state(), Some(LaunchState::Failed));
        assert!(self.fleet.view(AGENT).is_none());
        assert!(self.fleet.node_token(AGENT).is_none());
        assert!(self.ledger.rows().is_empty());
        self.no_old_path();
    }

    fn no_old_path(&self) {
        let seen = self.seen();
        assert!(
            !seen.iter().any(|call| call.contains("/v1/cloud/vms")),
            "{seen:?}"
        );
    }
}

async fn record(seen: Seen, request: Request, next: Next) -> Response {
    seen.lock()
        .push(format!("{} {}", request.method(), request.uri().path()));
    next.run(request).await
}

/// The fake API with `node` on one local port, and a fleet signed in to it
/// that probes `node` there.
async fn fixture(node: Router) -> Fixture {
    let backend = Arc::new(FakeBackend::default());
    serve(Arc::clone(&backend), backend.router().merge(node)).await
}

async fn serve(backend: Arc<FakeBackend>, app: Router) -> Fixture {
    let seen = Seen::default();
    let recorded = Arc::clone(&seen);
    let app = app.layer(middleware::from_fn(move |r, n| {
        record(Arc::clone(&recorded), r, n)
    }));
    let dir = tempfile::tempdir().unwrap();
    let mut provider = provider(&dir);
    sign_in(&provider, TOKEN);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    provider.endpoint = format!("{base}/v1/cloud/fleet");
    provider.node_base = Some(base);
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let ledger = Arc::new(MemoryLedger::default());
    let fleet = VmFleet::new(Arc::new(provider), ledger.clone(), fixture_settings());
    Fixture {
        fleet,
        ledger,
        backend,
        seen,
        server,
        _dir: dir,
    }
}

#[tokio::test]
async fn managed_request_guards_reject_each_unsupported_input_before_bootstrap() {
    let f = fixture(Router::new()).await;
    type Mutate = fn(&mut ProvisionRequest);
    let cases: &[(&str, Mutate)] = &[
        ("fork", |r| r.origin = MachineOrigin::Fork("source".into())),
        ("snapshot", |r| {
            r.origin = MachineOrigin::Snapshot("saved".into());
        }),
        ("seal", |r| r.seal.push("agent".into())),
        ("secrets", |r| r.secrets.push("secret".into())),
        ("repo secret", |r| r.repo_secret = Some("repo".into())),
        ("git", |r| {
            r.git = Some(serde_json::from_value(json!({"branch":"main"})).unwrap());
        }),
        ("plan", |r| {
            r.plans
                .push(serde_json::from_value(json!({"provider":"test", "env":"PLAN"})).unwrap());
        }),
        ("vault", |r| {
            r.vault_env
                .push(serde_json::from_value(json!({"env":"TOKEN", "secret":"test"})).unwrap());
        }),
        ("build update", |r| r.update_to = Some(vec![1])),
    ];
    for (field, mutate) in cases {
        let mut req = request();
        mutate(&mut req);
        assert!(
            matches!(
                f.fleet.provision(req).await,
                Err(CloudError::BadState {
                    op: "bootstrap",
                    ..
                })
            ),
            "{field}"
        );
        assert!(f.seen().is_empty(), "{field} reached the API");
    }
    assert!(f.fleet.view(AGENT).is_none());
    assert!(f.ledger.rows().is_empty());
}

const PROCESS: &str = "31a21f7c-8970-43da-b711-a68abf635946";

const RUN: &str = "66cd060a-98c7-4966-a989-1b49c74e442a";

/// The node's processes API as the first-turn model check uses it, its runs ending
/// `status`. Delete signals `deleting` and waits until `release` is
/// first notified.
fn probe_stub(
    status: &'static str,
    deleting: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
) -> (Router, UnboundedReceiver<&'static str>) {
    let (create, calls) = mpsc::unbounded_channel();
    let (trigger, poll, remove) = (create.clone(), create.clone(), create.clone());
    let app = Router::new()
        .route(
            "/v1/processes",
            post(
                move |headers: HeaderMap, Json(mut body): Json<Value>| async move {
                    check_node_auth(&headers);
                    create.send("create").unwrap();
                    assert_eq!(body["enabled"], false);
                    body["id"] = json!(PROCESS);
                    Json(json!({"ok":true, "process":body}))
                },
            ),
        )
        .route(
            &format!("/v1/processes/{PROCESS}/trigger"),
            post(move |headers: HeaderMap| async move {
                check_node_auth(&headers);
                trigger.send("trigger").unwrap();
                Json(json!({"ok":true, "run":run("running")}))
            }),
        )
        .route(
            &format!("/v1/processes/{PROCESS}/runs"),
            get(move |headers: HeaderMap| async move {
                check_node_auth(&headers);
                poll.send("poll").unwrap();
                Json(json!({"ok":true, "runs":[run(status)]}))
            }),
        )
        .route(
            &format!("/v1/processes/{PROCESS}"),
            delete(move |headers: HeaderMap| async move {
                check_node_auth(&headers);
                remove.send("delete").unwrap();
                deleting.notify_one();
                release.notified().await;
                // Released once, released for every later probe too.
                release.notify_one();
                Json(json!({"ok":true}))
            }),
        );
    (app, calls)
}

/// A probe stub whose delete answers at once.
fn released_probe(status: &'static str) -> (Router, UnboundedReceiver<&'static str>) {
    let release = Arc::new(tokio::sync::Notify::new());
    release.notify_one();
    probe_stub(status, Arc::default(), release)
}

fn run(status: &str) -> Value {
    let mut record = json!({"run_id":RUN,"process_id":PROCESS,"status":status});
    if status == "failure" {
        record["error"] = json!(format!("unauthorized: PRIVATE Bearer {}", "a".repeat(64)));
    }
    record
}

fn check_probe_calls(calls: &mut UnboundedReceiver<&'static str>) {
    for expected in ["create", "trigger", "poll", "delete"] {
        assert_eq!(calls.try_recv().unwrap(), expected);
    }
    assert!(calls.try_recv().is_err());
}

/// A launch ran no model turn on its node: that waits for the first turn.
fn no_model_turn(calls: &mut UnboundedReceiver<&'static str>) {
    assert!(calls.try_recv().is_err(), "no model turn at launch");
}

/// The node is called with the launch's node token, never the ZID token.
fn check_node_auth(headers: &HeaderMap) {
    let value = headers["authorization"].to_str().unwrap();
    let token = value.strip_prefix("Bearer ").unwrap();
    assert!(
        token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()),
        "{value}"
    );
}

fn fixture_settings() -> FleetSettings {
    FleetSettings {
        install: "test".into(),
        size: MachineSize::S2x8,
        isolated: true,
        shared: false,
        idle_hibernate: Duration::ZERO,
        idle_standby: Duration::ZERO,
    }
}
