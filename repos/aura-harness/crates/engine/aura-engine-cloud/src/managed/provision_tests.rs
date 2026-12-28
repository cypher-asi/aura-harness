mod cancellation;
mod launch;
mod model;
mod plan_limit;
mod stages;
use super::tests::{provider, receipt, sign_in};
use super::*;
use crate::fleet::{FleetSettings, MemoryLedger, ProvisionRequest, VmFleet, VmState};
use aura_core_types::VmEvent;
use axum::{
    http::HeaderMap,
    routing::{delete, get, post},
    Json, Router,
};
use serde_json::{json, Value};
use tokio::sync::mpsc::{self, UnboundedReceiver};

const SLOT: &str = "one";
const OWNER: &str = "owner";
const BUILD: &str = "0123456789abcdef";

fn request() -> ProvisionRequest {
    ProvisionRequest {
        agent: "agent-id".into(),
        agent_zns: "0://terminal/test".into(),
        code: None,
        project: "project".into(),
        name: SLOT.into(),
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

struct Fixture {
    fleet: VmFleet,
    ledger: Arc<MemoryLedger>,
    calls: UnboundedReceiver<Value>,
    server: Option<tokio::task::JoinHandle<()>>,
    _dir: tempfile::TempDir,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(server) = &self.server {
            server.abort();
        }
    }
}

async fn fixture(node: Router) -> Fixture {
    let (tx, calls) = mpsc::unbounded_channel();
    let app = node.route(
        "/v1/cloud/{service}",
        post(
            move |headers: HeaderMap, Json(body): Json<Value>| async move {
                if body["action"] == "select" {
                    return (StatusCode::OK, Json(super::tests::selection()));
                }
                tx.send(body.clone()).unwrap();
                assert_eq!(headers["authorization"], "Bearer fleet-token");
                if body["name"] != SLOT {
                    return (StatusCode::FORBIDDEN, Json(json!({})));
                }
                (
                    StatusCode::OK,
                    Json(match body["action"].as_str() {
                        Some("bootstrap") => receipt(),
                        Some("cancel") => json!({"machines": []}),
                        other => panic!("unexpected fleet action: {other:?}"),
                    }),
                )
            },
        ),
    );
    serve(app, calls).await
}

async fn serve(app: Router, calls: UnboundedReceiver<Value>) -> Fixture {
    serve_signed(app, calls, "fleet-token").await
}

/// As [`serve`], signed in to ZID with `token`.
async fn serve_signed(app: Router, calls: UnboundedReceiver<Value>, token: &str) -> Fixture {
    serve_prepared(app, calls, token, |_| ()).await
}

/// As [`serve_signed`], with the provider as `prepare` leaves it.
async fn serve_prepared(
    app: Router,
    calls: UnboundedReceiver<Value>,
    token: &str,
    prepare: impl FnOnce(&ManagedProvider),
) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let provider = provider(&dir);
    sign_in(&provider, token);
    prepare(&provider);
    // The restricted orchestration suite runs the same API and probe
    // routes in process. Transport deadline tests still need real sockets.
    if std::env::var_os("AURA_TEST_IN_PROCESS_FLEET").is_some() {
        return with_api(dir, provider, super::fixture::serve(app), calls, None);
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    with_api(dir, provider, base, calls, Some(server))
}

fn with_api(
    dir: tempfile::TempDir,
    mut provider: ManagedProvider,
    base: String,
    calls: UnboundedReceiver<Value>,
    server: Option<tokio::task::JoinHandle<()>>,
) -> Fixture {
    provider.endpoint = format!("{base}/v1/cloud/fleet");
    provider.health_origin = Some(base.clone());
    let ledger = Arc::new(MemoryLedger::default());
    let settings = fixture_settings();
    let mut fleet = VmFleet::new(Arc::new(provider), ledger.clone(), settings);
    fleet.managed_probe_base = Some(base);
    Fixture {
        fleet,
        ledger,
        calls,
        server,
        _dir: dir,
    }
}

#[tokio::test]
async fn managed_request_guards_reject_each_unsupported_input_before_bootstrap() {
    let mut f = fixture(Router::new()).await;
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
        assert!(f.calls.try_recv().is_err(), "{field} reached the API");
    }
    assert!(f.fleet.view(&request().agent).is_none());
    assert!(f.ledger.rows().is_empty());
}

fn bootstrap_call() -> Value {
    json!({"action":"bootstrap","install":"test","sha256":"a".repeat(64), "name": SLOT, "agent":request().agent, "owner":OWNER})
}

#[tokio::test]
async fn managed_failed_probe_discards_the_slot_without_publishing_it() {
    let deleting = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    release.notify_one();
    let (stub, mut calls) = probe_stub("failure", deleting, release);
    let mut f = fixture(stub).await;
    let agent = request().agent;
    assert!(matches!(
        f.fleet.provision(request()).await,
        Err(CloudError::Node { .. })
    ));
    check_probe_calls(&mut calls);
    assert!(f.fleet.view(&agent).is_none());
    assert!(f.fleet.node_token(&agent).is_none());
    assert!(f.ledger.rows().is_empty());
    assert_eq!(f.calls.try_recv().unwrap(), bootstrap_call());
    let cleanup = tokio::time::timeout(Duration::from_secs(5), f.calls.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        cleanup,
        json!({"action":"cancel", "name":SLOT, "generation":"c".repeat(64)})
    );
}

const PROCESS: &str = "31a21f7c-8970-43da-b711-a68abf635946";

const RUN: &str = "66cd060a-98c7-4966-a989-1b49c74e442a";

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
                Json(json!({"ok":true}))
            }),
        );
    (app, calls)
}

/// The run a node reports as `status`; `limit` is a failure the model's
/// usage limit caused, `failure` one its refused sign-in did.
fn run(status: &str) -> Value {
    let code = match status {
        "failure" => Some("unauthorized"),
        "limit" => Some("limit_reached"),
        _ => None,
    };
    let status = if code.is_some() { "failure" } else { status };
    let mut record = json!({"run_id":RUN,"process_id":PROCESS,"status":status});
    if let Some(code) = code {
        record["error"] = json!(format!("{code}: PRIVATE Bearer {}", "a".repeat(64)));
    }
    record
}

fn check_probe_calls(calls: &mut UnboundedReceiver<&'static str>) {
    for expected in ["create", "trigger", "poll", "delete"] {
        assert_eq!(calls.try_recv().unwrap(), expected);
    }
    assert!(calls.try_recv().is_err());
}

fn check_node_auth(headers: &HeaderMap) {
    assert_eq!(
        headers["authorization"].to_str().unwrap(),
        format!("Bearer {}", "a".repeat(64))
    );
}

#[tokio::test]
async fn managed_publishes_the_ready_claim_only_after_probe_cleanup() {
    let deleting = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let (stub, mut calls) = probe_stub("success", deleting.clone(), release.clone());
    let mut f = fixture(stub).await;
    let agent = request().agent;
    let check_unpublished = async {
        tokio::time::timeout(Duration::from_secs(5), deleting.notified())
            .await
            .expect("the probe reached its last step");
        assert!(f.fleet.view(&agent).is_none());
        assert!(f.fleet.node_token(&agent).is_none());
        assert!(f.ledger.rows().is_empty());
        release.notify_one();
    };
    let (result, ()) = tokio::join!(f.fleet.provision(request()), check_unpublished);
    let view = result.unwrap();
    check_probe_calls(&mut calls);
    assert_eq!(view.state, VmState::Ready);
    assert_eq!(view.machine.name, SLOT);
    assert_eq!(view.owner, OWNER);
    assert_eq!(f.fleet.node_token(&agent).unwrap().expose(), "a".repeat(64));
    assert_eq!(f.fleet.node_build(&agent).as_deref(), Some(BUILD));
    assert_eq!(
        f.ledger.events(&view.ledger),
        [VmEvent::Created, VmEvent::Claimed]
    );
    assert_eq!(f.calls.try_recv().unwrap(), bootstrap_call());
    assert!(f.calls.try_recv().is_err());
}

#[tokio::test]
async fn managed_selection_mismatch_never_allocates() {
    let mut f = fixture(Router::new()).await;
    let mut req = request();
    req.name = "another-slot".into();
    let agent = req.agent.clone();
    assert!(matches!(
        f.fleet.provision(req).await,
        Err(CloudError::InvalidResponse { op: "select", .. })
    ));
    assert!(f.calls.try_recv().is_err());
    assert!(f.fleet.view(&agent).is_none());
    assert!(f.ledger.rows().is_empty());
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
