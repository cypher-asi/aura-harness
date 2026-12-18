//! The launch driver against the real `/v1/cloud/launches` router over
//! `aura-launch`'s fakes, served in process: an API without launches, a
//! launch to ready and its cancel, the server's failure shown as written, a lost
//! reply, and a code this build does not know.

use super::super::tests::{provider, sign_in};
use super::super::ManagedProvider;
use crate::provider::ManagedBootstrap;
use crate::CloudError;
use aura_launch::fake::{FakeBackend, BASE, BUILD, TOKEN};
use aura_launch::wire::messages::{self, Prerequisite};
use aura_launch::wire::{Code, LaunchState, Next, Phase};
use axum::extract::Request;
use axum::middleware::{self, Next as Layer};
use axum::response::{IntoResponse, Response};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

const AGENT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OWNER: &str = "0123abcd";

/// `app` on a local port, and a provider signed in to it.
async fn serve(dir: &tempfile::TempDir, app: axum::Router) -> ManagedProvider {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut fleet = provider(dir);
    sign_in(&fleet, TOKEN);
    fleet.endpoint = format!("{origin}/v1/cloud/fleet");
    fleet
}

async fn launch(fleet: &ManagedProvider) -> Result<crate::provider::BootstrappedAgent, CloudError> {
    fleet.launch(BASE, AGENT, OWNER, "desktop", None).await
}

/// Every request a fake API received, as `METHOD path`.
type Seen = Arc<parking_lot::Mutex<Vec<String>>>;

async fn record(seen: Seen, request: Request, next: Layer) -> Response {
    seen.lock()
        .push(format!("{} {}", request.method(), request.uri().path()));
    next.run(request).await
}

fn recorded(app: axum::Router) -> (axum::Router, Seen) {
    let seen = Seen::default();
    let kept = Arc::clone(&seen);
    let app = app.layer(middleware::from_fn(move |r, n| {
        record(Arc::clone(&kept), r, n)
    }));
    (app, seen)
}

async fn start(fleet: &ManagedProvider) -> Result<crate::provider::BootstrappedAgent, CloudError> {
    ManagedBootstrap::bootstrap(fleet, BASE, AGENT, OWNER, "desktop", None).await
}

/// An API that does not serve launch protocol 1: since B9 there is no
/// other path, so the start fails saying the API must be updated, and no
/// `/v1/cloud/vms` request is made.
#[tokio::test]
async fn an_api_without_launches_fails_service_not_ready_and_asks_nothing_else() {
    let older = axum::Router::new().route(
        "/v1/cloud/launches/capabilities",
        axum::routing::get(|| async { axum::Json(serde_json::json!({"launch_protocol": 2})) }),
    );
    for api in [axum::Router::new(), older] {
        let (app, seen) = recorded(api);
        let dir = tempfile::tempdir().unwrap();
        let fleet = serve(&dir, app).await;
        let error = start(&fleet).await.err().unwrap();
        let CloudError::Launch(failure) = &error else {
            panic!("{error:?}")
        };
        let expected = messages::service_not_ready(&Prerequisite::LaunchProtocol);
        assert_eq!(failure.code, Code::ServiceNotReady);
        assert_eq!(failure.next, Next::ContactSupport);
        assert_eq!(error.to_string(), expected.to_string());
        assert!(!error.is_retryable_launch());
        assert_eq!(
            *seen.lock(),
            ["GET /v1/cloud/launches/capabilities"],
            "no /v1/cloud/vms request"
        );
    }
}

/// Answer the first capabilities request as an unreachable API would.
async fn drop_first_capabilities(lost: Arc<AtomicU32>, request: Request, next: Layer) -> Response {
    let asked = request.uri().path().ends_with("/capabilities");
    if asked && lost.fetch_add(1, Ordering::SeqCst) == 0 {
        return axum::http::StatusCode::BAD_GATEWAY.into_response();
    }
    next.run(request).await
}

/// No answer is not kept: the start fails as the API being unreachable,
/// which placement retries, and the next start asks again and launches.
/// Once answered, the protocol is not asked again.
#[tokio::test]
async fn an_unanswered_capabilities_request_fails_unreachable_and_is_asked_again() {
    let backend = Arc::new(FakeBackend::default());
    let asked = Arc::new(AtomicU32::new(0));
    let counter = Arc::clone(&asked);
    let (app, seen) = recorded(backend.router().layer(middleware::from_fn(move |r, n| {
        drop_first_capabilities(Arc::clone(&counter), r, n)
    })));
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, app).await;
    let error = start(&fleet).await.err().unwrap();
    let CloudError::Launch(failure) = &error else {
        panic!("{error:?}")
    };
    assert_eq!(failure.code, Code::ApiUnreachable);
    assert_eq!(failure.phase, Phase::Preflight);
    assert!(error.is_retryable_launch(), "placement retries it");
    assert!(backend.store.contents().launches.is_empty());
    let slot = start(&fleet).await.unwrap();
    assert_eq!(asked.load(Ordering::SeqCst), 2, "asked again");
    ManagedBootstrap::cancel(&fleet, &slot.machine)
        .await
        .unwrap();
    start(&fleet).await.unwrap();
    assert_eq!(asked.load(Ordering::SeqCst), 2, "an answer is kept");
    assert!(!seen
        .lock()
        .iter()
        .any(|call| call.contains("/v1/cloud/vms")));
}

/// A cancel reaches only the launch whose machine it names: an earlier
/// machine of the same name (another generation) is refused and sends
/// nothing.
#[tokio::test]
async fn a_cancel_for_another_generation_of_the_name_sends_nothing() {
    let backend = Arc::new(FakeBackend::default());
    let (app, seen) = recorded(backend.router());
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, app).await;
    let slot = launch(&fleet).await.unwrap();
    let mut earlier = slot.machine.clone();
    earlier
        .labels
        .insert("aura.generation".into(), "f".repeat(64));
    let sent = seen.lock().len();
    assert!(matches!(
        ManagedBootstrap::cancel(&fleet, &earlier).await,
        Err(CloudError::BadState { op: "cancel", .. })
    ));
    assert_eq!(seen.lock().len(), sent, "nothing sent");
    assert_eq!(backend.provider.state().vms.len(), 1);
    ManagedBootstrap::cancel(&fleet, &slot.machine)
        .await
        .unwrap();
    assert!(backend.provider.state().vms.is_empty());
}

#[tokio::test]
async fn a_launch_runs_to_ready_with_this_clients_token_and_cancels_clean() {
    let backend = Arc::new(FakeBackend::default());
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, backend.router()).await;
    let slot = launch(&fleet).await.unwrap();
    assert_eq!(slot.machine.name, BASE);
    assert_eq!(slot.machine.domain, format!("{BASE}.boxd.sh"));
    assert_eq!(slot.claimed.build.as_deref(), Some(BUILD));
    assert!(slot.claimed.tools.contains(&"git_ship".to_owned()));
    let claimed = backend.node.script().claims.clone();
    let token =
        aura_launch::wire::NodeToken::try_from(slot.node_token.expose().to_owned()).unwrap();
    assert_eq!(claimed, vec![(BASE.to_owned(), token.hash().to_hex())]);
    fleet.ready(&slot.machine, &"d".repeat(40)).await.unwrap();
    let state = backend
        .store
        .contents()
        .launches
        .values()
        .next()
        .unwrap()
        .state;
    assert_eq!(state, LaunchState::Ready);
    ManagedBootstrap::cancel(&fleet, &slot.machine)
        .await
        .unwrap();
    assert!(backend.provider.state().vms.is_empty());
    assert!(backend.store.contents().rows.is_empty());
}

#[tokio::test]
async fn a_failed_launch_shows_the_servers_message_and_is_retryable_once_clean() {
    let backend = Arc::new(FakeBackend::default());
    backend.node.script().start_exit = 1;
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, backend.router()).await;
    let error = launch(&fleet).await.err().unwrap();
    let CloudError::Launch(failure) = &error else {
        panic!("{error:?}")
    };
    assert_eq!(failure.code, Code::NodeStartFailed);
    let shown = error.to_string();
    assert!(
        shown.starts_with(&format!(
            "The Aura node on VM `{BASE}` failed to start with exit code 1."
        )),
        "{shown}"
    );
    assert!(shown.ends_with("Try again."), "{shown}");
    assert!(error.is_retryable_launch(), "cleaned and asks for a retry");
    assert!(backend.provider.state().vms.is_empty());
}

#[tokio::test]
async fn a_refusal_before_anything_is_made_is_shown_and_waits_for_the_user() {
    let backend = Arc::new(FakeBackend::default());
    backend.caller().access = aura_launch::phases::Access::NotWriter;
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, backend.router()).await;
    let error = launch(&fleet).await.err().unwrap();
    assert!(
        error
            .to_string()
            .ends_with("Ask an administrator of this account."),
        "{error}"
    );
    assert!(!error.is_retryable_launch());
}

/// Lose the answer of the first advance, as a killed function does.
async fn lose_first_advance(lost: Arc<AtomicU32>, request: Request, next: Layer) -> Response {
    let advance = request.uri().path().ends_with("/advance");
    let response = next.run(request).await;
    if advance && lost.fetch_add(1, Ordering::SeqCst) == 0 {
        return axum::http::StatusCode::BAD_GATEWAY.into_response();
    }
    response
}

#[tokio::test]
async fn a_lost_advance_reply_is_advanced_again_and_makes_one_machine() {
    let backend = Arc::new(FakeBackend::default());
    let lost = Arc::new(AtomicU32::new(0));
    let counter = Arc::clone(&lost);
    let app = backend.router().layer(middleware::from_fn(move |r, n| {
        lose_first_advance(Arc::clone(&counter), r, n)
    }));
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, app).await;
    let slot = launch(&fleet).await.unwrap();
    assert_eq!(slot.machine.name, BASE);
    assert!(lost.load(Ordering::SeqCst) >= 2, "advanced again");
    assert_eq!(
        backend
            .provider
            .calls_of(aura_launch::fake::Call::Create)
            .len(),
        1
    );
    assert_eq!(backend.provider.state().vms.len(), 1);
}

/// A server newer than this build answers with a code it does not know:
/// the client shows the server's message, not a generic denial.
#[tokio::test]
async fn an_unknown_code_from_a_newer_server_shows_its_message() {
    let body = std::fs::read_to_string(
        aura_launch::fixtures::dir().join("unknown_code_extra_fields.json"),
    )
    .unwrap();
    let app = axum::Router::new()
        .route(
            "/v1/cloud/launches/capabilities",
            axum::routing::get(|| async { axum::Json(serde_json::json!({"launch_protocol": 1})) }),
        )
        .route(
            "/v1/cloud/launches",
            axum::routing::post(move || {
                let body = body.clone();
                async move { (axum::http::StatusCode::CONFLICT, body) }
            }),
        );
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, app).await;
    let error = launch(&fleet).await.err().unwrap();
    let CloudError::Launch(failure) = &error else {
        panic!("{error:?}")
    };
    assert_eq!(failure.next, Next::Unknown);
    assert_eq!(
        error.to_string(),
        "boxd is recalibrating this account's quota. Launches resume within the hour."
    );
    assert!(!error.is_retryable_launch());
}

#[tokio::test]
async fn a_launched_machine_sleeps_wakes_and_is_destroyed_through_its_launch() {
    use crate::provider::VmProvider;
    let backend = Arc::new(FakeBackend::default());
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, backend.router()).await;
    let slot = launch(&fleet).await.unwrap();
    fleet.ready(&slot.machine, &"d".repeat(40)).await.unwrap();
    let state = |b: &FakeBackend| b.store.contents().launches.values().next().unwrap().state;
    VmProvider::hibernate(&fleet, BASE).await.unwrap();
    assert_eq!(state(&backend), LaunchState::Sleeping);
    VmProvider::wake(&fleet, BASE).await.unwrap();
    assert_eq!(state(&backend), LaunchState::Ready);
    VmProvider::destroy(&fleet, BASE).await.unwrap();
    assert_eq!(state(&backend), LaunchState::Failed);
    assert!(backend.provider.state().vms.is_empty());
    assert!(backend.store.contents().rows.is_empty());
}
