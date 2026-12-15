//! Managed queue route isolation, process pins and rollback against a
//! temporary local Git remote. Never consult the real runner workspace.

use super::super::{resume_saved_runner, ManagedMode};
use super::queue::{node, repo};
use super::support::{call, claim, cloud_state, NODE_TOKEN};
use crate::gateway::{create_router, RouterState};
use aura_exec_merge_queue::lease::{LeaseTimes, Ownership, RemoteLease};
use aura_exec_merge_queue::runner::{CheckConfinement, QueueRunner, RunnerSpec};
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::Arc;
use tower::ServiceExt;

const PATH: &str = "/v1/queue/managed";
const IDENTITY: &str = r#"{"name":"test","instance_id":"vm-1","repository":"org/repo","repository_id":42,"target":"main","build":"abc"}"#;

async fn managed(state: &RouterState, request: Value) -> (StatusCode, Value) {
    node(state, "POST", PATH, Some(request)).await
}

#[tokio::test]
async fn managed_route_is_exclusive() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = cloud_state(dir.path());
    claim(&state);
    let probe = json!({"action":"probe"});
    assert_eq!(
        managed(&state, probe.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    state.managed_runner = ManagedMode::parse("{}");
    assert_eq!(
        managed(&state, probe.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    assert!(resume_saved_runner(&state).is_none());
    assert_eq!(
        node(&state, "POST", "/v1/queue/start", None).await.0,
        StatusCode::NOT_FOUND
    );

    state.managed_runner = ManagedMode::parse(IDENTITY);
    assert!(resume_saved_runner(&state).is_none());
    for (method, path) in [
        ("POST", "start"),
        ("POST", "restart"),
        ("POST", "release"),
        ("GET", "live"),
        ("GET", "page"),
    ] {
        assert_eq!(
            node(&state, method, &format!("/v1/queue/{path}"), None)
                .await
                .0,
            StatusCode::NOT_FOUND
        );
    }
}

#[tokio::test]
async fn managed_route_is_authenticated_and_local() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = cloud_state(dir.path());
    claim(&state);
    state.managed_runner = ManagedMode::parse(IDENTITY);
    let probe = json!({"action":"probe"});
    assert_eq!(
        call(&state, "POST", PATH, None, Some(probe.clone()))
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let request = Request::post(PATH)
        .header("authorization", format!("Bearer {NODE_TOKEN}"))
        .header("content-type", "application/json")
        .extension(ConnectInfo(
            "192.0.2.1:54321".parse::<SocketAddr>().unwrap(),
        ))
        .body(Body::from(probe.to_string()))
        .unwrap();
    let response = create_router(state.clone()).oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // A local runner uses the regular node token, even on a loopback
    // configuration that normally wouldn't require authentication.
    state.config.cloud_node = false;
    state.config.require_auth = false;
    state.config.auth_token = NODE_TOKEN.into();
    state.cloud = crate::cloud_node::CloudNode::new(&state.config);
    assert_eq!(
        call(&state, "POST", PATH, None, Some(probe.clone()))
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let (status, boot) = managed(&state, probe.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let id = boot["process_id"].as_str().unwrap();
    assert_eq!(id.len(), 64);
    assert!(id
        .bytes()
        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    let mut expected: Value = serde_json::from_str(IDENTITY).unwrap();
    expected["process_id"] = json!(id);
    expected["lease"] = Value::Null;
    expected["result"] = Value::Null;
    assert_eq!(boot, expected);
    assert_eq!(managed(&state, probe.clone()).await.1, boot);
    state.managed_runner = ManagedMode::parse(IDENTITY);
    assert_ne!(managed(&state, probe).await.1["process_id"], id);
}

#[tokio::test]
async fn refuse_unpinned_requests_and_invalid_journals_before_opening_clone() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = cloud_state(dir.path());
    state.managed_runner = ManagedMode::parse(IDENTITY);
    claim(&state);
    let (_, boot) = managed(&state, json!({"action":"probe"})).await;
    let id = &boot["process_id"];
    for action in [
        "stage",
        "page",
        "entries",
        "act",
        "log",
        "drain",
        "release-if-drained",
    ] {
        for process in [Value::Null, json!("old")] {
            let ask = json!({"action":action, "epoch":1, "process_id":process});
            assert_eq!(managed(&state, ask).await.0, StatusCode::CONFLICT);
        }
        let ask = json!({"action":action, "process_id":id});
        assert_eq!(managed(&state, ask).await.0, StatusCode::BAD_REQUEST);
    }
    let ask = |body: Value| json!({"action":"stage","process_id":id,"epoch":1,"body":body});
    for body in [
        json!({"owner":"runner:wrong","next_seq":1,"entries":[],"paused":null}),
        json!({"owner":"hub:","next_seq":1,"entries":[],"paused":null}),
        json!({"owner":"hub:a","next_seq":1,"entries":[]}),
    ] {
        assert_eq!(managed(&state, ask(body)).await.0, StatusCode::BAD_REQUEST);
    }
    let running = json!({"id":"q1","branch":"a","head":"abc","status":"running","enqueued_at":"2025-01-01T00:00:00Z"});
    let body = json!({"owner":"hub:a","next_seq":2,"entries":[running],"paused":null});
    assert_eq!(managed(&state, ask(body)).await.0, StatusCode::CONFLICT);
    assert!(state.queue.lock().await.is_none());
    assert!(!dir.path().join("merge-queue-runner.json").exists());
}

async fn transferred(dir: &std::path::Path) -> (RemoteLease, Arc<QueueRunner>) {
    let (clone, _) = repo(dir);
    let times = LeaseTimes::default();
    let hub = RemoteLease::new(dir.join("seed"), "origin", "hub:test", times);
    assert_eq!(hub.claim().await, Ownership::Owned);
    hub.transfer_to(1, "runner:test").await.unwrap();
    let spec = RunnerSpec {
        repo: clone,
        work: dir.join("work"),
        remote: "origin".into(),
        owner: "runner:test".into(),
        repository_id: None,
        checks: CheckConfinement::Jail,
    };
    let runner = Arc::new(QueueRunner::standby(spec, None, times, 2).await.unwrap());
    (hub, runner)
}

async fn confirmed(state: &RouterState) -> Value {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let (_, response) = managed(state, json!({"action":"probe"})).await;
            if response["lease"]["epoch"] == 2 {
                break response;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("runner confirmed the transferred lease")
}

async fn drain(state: &RouterState, request: &Value) {
    // An idle processor can still be inside its first step. A false
    // answer sets the drain but asks the caller to wait for that step.
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let (status, answer) = managed(state, request.clone()).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(answer["lease"]["owner"], "runner:test");
            if answer["result"].as_bool().unwrap() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("runner drained after its first step");
}

#[tokio::test]
async fn only_the_confirmed_epoch_may_drain_and_release() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = cloud_state(dir.path());
    state.managed_runner = ManagedMode::parse(IDENTITY);
    claim(&state);
    let (hub, runner) = transferred(dir.path()).await;
    *state.queue.lock().await = Some(Arc::clone(&runner));
    let boot = confirmed(&state).await;
    let ask = |action: &str, epoch: u64| {
        json!({
            "action":action, "process_id":boot["process_id"], "epoch":epoch, "body":{"hold_secs":60}
        })
    };
    assert_eq!(
        managed(&state, ask("drain", 1)).await.0,
        StatusCode::CONFLICT
    );
    assert!(!runner.queue().drained());
    assert_eq!(
        managed(&state, ask("release-if-drained", 2)).await.0,
        StatusCode::CONFLICT
    );
    drain(&state, &ask("drain", 2)).await;
    assert!(runner.queue().drained());
    assert_eq!(
        managed(&state, ask("release-if-drained", 1)).await.0,
        StatusCode::CONFLICT
    );
    let (status, released) = managed(&state, ask("release-if-drained", 2)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(released["result"]["owner"], "runner:test");
    assert!(released["lease"].is_null());
    assert!(state.queue.lock().await.is_none());
    assert!(hub.peek().await.unwrap().unwrap().expires_at <= chrono::Utc::now());
}
