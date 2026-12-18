//! The client phases of a launch (`managed/launch/client.rs`) on a hub
//! whose fleet launches through the fake API, against a stub node: sync,
//! then the probe, then `ready` with the seeded commit, each as its boot
//! stage; a failed probe sends no `ready` and its machine is then
//! cancelled clean by the placement's rollback.

use super::*;
use crate::delta::{HistoryBundle, SEED_PATH};
use crate::hub::test_support::launch_hub;
use crate::hub::{CloudHub, PlaceRequest};
use crate::work_recovery::WORK_PATH;
use crate::{BootEvent, BootReporter, BootStage, StageState};
use aura_core_types::AgentId;
use axum::body::{to_bytes, Body};
use axum::http::StatusCode;
use axum::response::IntoResponse;

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const BRANCH: &str = "aura/client-phases";

/// The node routes the client phases call: the seed upload (refused with
/// 409 unless `seeds`), the record import and the workspace inspection,
/// which answers `work`.
fn node(seeds: bool, work: StatusCode) -> Router {
    let agent = format!("/agents/{AGENT}/head");
    Router::new()
        .route(
            SEED_PATH,
            get(move |headers: HeaderMap| async move {
                check_node_auth(&headers);
                if !seeds {
                    return StatusCode::CONFLICT.into_response();
                }
                (StatusCode::ACCEPTED, [("x-aura-offset", "0")]).into_response()
            })
            .post(|headers: HeaderMap| async move {
                check_node_auth(&headers);
                let commit = headers["x-aura-commit"].clone();
                (StatusCode::NO_CONTENT, [("x-aura-commit", commit)])
            }),
        )
        .route(&agent, get(|| async { Json(json!({"head_seq": 0})) }))
        .route(
            "/v1/sync/import",
            post(|Json(body): Json<Value>| async move {
                assert_eq!(body["agent_id"], AGENT);
                Json(json!({"head_seq": 0}))
            }),
        )
        .route(
            WORK_PATH,
            post(
                move |headers: HeaderMap, Json(body): Json<Value>| async move {
                    check_node_auth(&headers);
                    assert_eq!(body, json!({"operation": "inspect", "member": AGENT}));
                    let reply = json!({"result": "inspection", "uncommitted": [], "unpushed": []});
                    (work, Json(reply)).into_response()
                },
            ),
        )
}

/// The `ready` bodies the API received.
type Readies = Arc<parking_lot::Mutex<Vec<Value>>>;

async fn keep_ready(readies: Readies, request: Request, next: Next) -> Response {
    if !request.uri().path().ends_with("/ready") {
        return next.run(request).await;
    }
    let (parts, body) = request.into_parts();
    let bytes = to_bytes(body, 1 << 16).await.unwrap();
    readies.lock().push(serde_json::from_slice(&bytes).unwrap());
    next.run(Request::from_parts(parts, Body::from(bytes)))
        .await
}

pub(super) struct Launched {
    pub(super) hub: Arc<CloudHub>,
    view: crate::fleet::MachineView,
    pub(super) backend: Arc<FakeBackend>,
    pub(super) seen: Seen,
    readies: Readies,
    server: tokio::task::JoinHandle<()>,
    _dir: tempfile::TempDir,
}

impl Drop for Launched {
    fn drop(&mut self) {
        self.server.abort();
    }
}

/// A machine launched and registered for [`AGENT`], its node `node`.
pub(super) async fn launched(node: Router) -> Launched {
    let backend = Arc::new(FakeBackend::default());
    let (seen, readies) = (Seen::default(), Readies::default());
    let (s, r) = (Arc::clone(&seen), Arc::clone(&readies));
    let app = backend
        .router()
        .merge(node)
        .layer(middleware::from_fn(move |q, n| {
            keep_ready(Arc::clone(&r), q, n)
        }))
        .layer(middleware::from_fn(move |q, n| {
            record(Arc::clone(&s), q, n)
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let dir = tempfile::tempdir().unwrap();
    let mut provider = provider(&dir);
    sign_in(&provider, TOKEN);
    provider.endpoint = format!("{base}/v1/cloud/fleet");
    provider.node_base = Some(base);
    let provider = Arc::new(provider);
    let store = aura_store_db::RocksStore::open(dir.path().join("db"), false).unwrap();
    let hub = launch_hub(dir.path(), Arc::new(store), Arc::clone(&provider)).unwrap();
    let install = hub.fleet().settings().install.clone();
    let slot = ManagedBootstrap::bootstrap(provider.as_ref(), BASE, AGENT, OWNER, &install, None)
        .await
        .unwrap();
    let view = hub.fleet().register_launched(&request(), slot).unwrap();
    Launched {
        hub,
        view,
        backend,
        seen,
        readies,
        server,
        _dir: dir,
    }
}

fn place_request() -> PlaceRequest {
    PlaceRequest {
        agent: AgentId::from_hex(AGENT).unwrap(),
        agent_zns: "0://terminal/test".into(),
        name: "test".into(),
        code: None,
        project_id: "project".into(),
        project_dir: std::path::PathBuf::from("/nonexistent"),
        build_command: None,
        fork_from: None,
        model: None,
        owner: aura_core_auth::Owner::Zid {
            user_id: "fixture".into(),
        },
        owner_name: None,
        clean: true,
    }
}

fn bundle() -> HistoryBundle {
    HistoryBundle {
        commit: COMMIT.into(),
        upstream: None,
        bytes: b"bundle".to_vec(),
    }
}

impl Launched {
    async fn finish(&self, boot: &BootReporter) -> CloudResult<()> {
        self.hub
            .finish_launch(&place_request(), &self.view, bundle(), BRANCH, boot)
            .await
    }

    pub(super) fn launch_state(&self) -> Option<LaunchState> {
        let contents = self.backend.store.contents();
        contents.launches.values().last().map(|launch| launch.state)
    }

    fn position(&self, call: &str) -> Option<usize> {
        self.seen.lock().iter().position(|seen| seen.contains(call))
    }
}

fn stages(events: &mut UnboundedReceiver<BootEvent>) -> Vec<(BootStage, StageState)> {
    let mut rows = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let BootEvent::Stage { stage, state } = event {
            rows.push((stage, state));
        }
    }
    rows
}

#[tokio::test]
async fn sync_then_the_probe_then_ready_with_the_seeded_commit() {
    let f = launched(node(true, StatusCode::OK)).await;
    assert_eq!(f.launch_state(), Some(LaunchState::ReadyServer));
    let (boot, mut events) = BootReporter::channel();
    f.finish(&boot).await.unwrap();
    assert!(matches!(
        stages(&mut events).as_slice(),
        [
            (BootStage::SyncFiles, StageState::Started),
            (BootStage::SyncFiles, StageState::Done { .. }),
            (BootStage::ImportRecord, StageState::Started),
            (BootStage::ImportRecord, StageState::Done { .. }),
            (BootStage::Probe, StageState::Started),
            (BootStage::Probe, StageState::Done { .. }),
        ]
    ));
    assert_eq!(f.launch_state(), Some(LaunchState::Ready));
    assert_eq!(
        f.readies.lock().as_slice(),
        [json!({"protocol": 1, "commit": COMMIT})]
    );
    let probed = f.position(WORK_PATH).unwrap();
    assert!(
        f.position("/v1/sync/import").unwrap() < probed,
        "probe after import"
    );
    assert!(
        probed < f.position("/ready").unwrap(),
        "ready after the probe"
    );
}

#[tokio::test]
async fn a_failed_probe_sends_no_ready_and_the_rollback_leaves_nothing() {
    let f = launched(node(true, StatusCode::CONFLICT)).await;
    let (boot, mut events) = BootReporter::channel();
    let error = f.finish(&boot).await.unwrap_err();
    assert!(
        matches!(&error, CloudError::Launch(failure)
            if failure.code == aura_launch::wire::Code::ShellProbeFailed),
        "{error:?}"
    );
    assert!(matches!(
        stages(&mut events).last(),
        Some((BootStage::Probe, StageState::Failed(note))) if note == &error.to_string()
    ));
    assert!(f.readies.lock().is_empty(), "no ready");
    assert_eq!(f.launch_state(), Some(LaunchState::ReadyServer));
    // What `hub/place/start.rs::rollback_start` does with it.
    let removed = f
        .hub
        .fleet()
        .cancel_claim(AGENT, &f.view.machine, "placement failed")
        .await
        .unwrap();
    assert_eq!(removed, Some(f.view.machine.id.clone()));
    assert!(f.backend.provider.state().vms.is_empty());
    assert_eq!(f.launch_state(), Some(LaunchState::Failed));
    assert!(!f
        .seen
        .lock()
        .iter()
        .any(|call| call.contains("/v1/cloud/vms")));
}

#[tokio::test]
async fn a_failed_upload_is_a_sync_failure_and_never_probes() {
    let f = launched(node(false, StatusCode::OK)).await;
    let error = f.finish(&BootReporter::none()).await.unwrap_err();
    assert!(
        matches!(&error, CloudError::Launch(failure)
            if failure.code == aura_launch::wire::Code::WorkspaceSyncFailed
                && failure.message.contains("uploading")),
        "{error:?}"
    );
    assert!(f.position(WORK_PATH).is_none(), "no probe");
    assert!(f.readies.lock().is_empty());
}
