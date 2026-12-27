//! The launch driver against the real `/v1/cloud/launches` router over
//! `aura-launch`'s fakes, served in process: protocol choice, a launch to
//! ready and its cancel, the server's failure shown as written, a lost
//! reply, and a code this build does not know.

use super::super::tests::{provider, sign_in};
use super::super::ManagedProvider;
use crate::provider::ManagedBootstrap;
use crate::CloudError;
use aura_launch::fake::{FakeBackend, BASE, BUILD, TOKEN};
use aura_launch::wire::{Code, LaunchState, Next};
use axum::extract::Request;
use axum::middleware::{self, Next as Layer};
use axum::response::{IntoResponse, Response};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

const AGENT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OWNER: &str = "0123abcd";

/// A provider signed in to the in-process API.
fn serve(dir: &tempfile::TempDir, app: axum::Router) -> ManagedProvider {
    let origin = crate::managed::fixture::serve(app);
    let mut fleet = provider(dir);
    sign_in(&fleet, TOKEN);
    fleet.endpoint = format!("{origin}/v1/cloud/fleet");
    fleet
}

async fn launch(fleet: &ManagedProvider) -> Result<crate::provider::BootstrappedAgent, CloudError> {
    fleet.bootstrap(BASE, AGENT, OWNER, "desktop", None).await
}

#[tokio::test]
async fn an_api_without_launches_keeps_the_old_path() {
    use super::super::tests::{receipt, selection};
    use axum::{routing::post, Json};
    use serde_json::Value;
    let older = axum::Router::new().route(
        "/v1/cloud/vms",
        post(|Json(body): Json<Value>| async move {
            Json(match body["action"].as_str() {
                Some("select") => selection(),
                Some("bootstrap") => receipt(),
                _ => panic!("unexpected legacy operation"),
            })
        }),
    );
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, older);
    assert!(!fleet.uses_launches().await.unwrap());
    let slot = fleet
        .bootstrap("one", "agent-id", "owner", "test", None)
        .await
        .unwrap();
    assert_eq!(slot.machine.name, "one");
    fleet.ready(&slot.machine).await.unwrap();
    assert!(fleet.launched.lock().is_empty());
    let backend = Arc::new(FakeBackend::default());
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, backend.router());
    assert!(fleet.uses_launches().await.unwrap());
}

#[tokio::test]
async fn a_launch_runs_to_ready_with_this_clients_token_and_cancels_clean() {
    let backend = Arc::new(FakeBackend::default());
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, backend.router());
    let slot = launch(&fleet).await.unwrap();
    assert_eq!(slot.machine.name, BASE);
    assert_eq!(slot.machine.domain, format!("{BASE}.boxd.sh"));
    assert_eq!(slot.claimed.build.as_deref(), Some(BUILD));
    assert!(slot.claimed.tools.contains(&"git_ship".to_owned()));
    let claimed = backend.node.script().claims.clone();
    let token =
        aura_launch::wire::NodeToken::try_from(slot.node_token.expose().to_owned()).unwrap();
    assert_eq!(claimed, vec![(BASE.to_owned(), token.hash().to_hex())]);
    fleet.ready(&slot.machine).await.unwrap();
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
    let fleet = serve(&dir, backend.router());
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
    let fleet = serve(&dir, backend.router());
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
    let fleet = serve(&dir, app);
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
    let fleet = serve(&dir, app);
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
    let fleet = serve(&dir, backend.router());
    let slot = launch(&fleet).await.unwrap();
    fleet.ready(&slot.machine).await.unwrap();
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

/// A provider that never launched the machine (the app restarted) has
/// its node claimed again by the member, and uses the token only for the
/// machine it asked about.
#[tokio::test]
async fn a_machine_another_run_launched_is_claimed_again_only_as_itself() {
    let backend = Arc::new(FakeBackend::default());
    let dir = tempfile::tempdir().unwrap();
    let slot = launch(&serve(&dir, backend.router())).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let restarted = serve(&dir, backend.router());

    let (token, claimed) = restarted.reclaim(&slot.machine, AGENT).await.unwrap();
    assert_ne!(token.expose(), slot.node_token.expose());
    assert_eq!(claimed.node_id, BASE);
    assert_eq!(claimed.build.as_deref(), Some(BUILD));
    let hash = aura_launch::wire::NodeToken::try_from(token.expose().to_owned())
        .unwrap()
        .hash()
        .to_hex();
    let claims = backend.node.script().claims.clone();
    assert_eq!(claims.last(), Some(&(BASE.to_owned(), hash)));

    // The API's answer names another domain than the hub knows the
    // machine by: no token is returned to send there.
    let mut elsewhere = slot.machine.clone();
    elsewhere.domain = format!("{BASE}.example.invalid");
    let error = restarted.reclaim(&elsewhere, AGENT).await.err().unwrap();
    assert!(
        matches!(error, CloudError::UnconfirmedBootstrap(_)),
        "{error:?}"
    );
    // A member with no launch is the server's refusal, as written.
    let other = "c".repeat(64);
    let error = restarted
        .reclaim(&slot.machine, &other)
        .await
        .err()
        .unwrap();
    assert!(matches!(error, CloudError::Launch(_)), "{error:?}");
}

#[tokio::test]
async fn an_api_from_before_the_claim_route_is_named_as_the_reason() {
    let backend = Arc::new(FakeBackend::default());
    let dir = tempfile::tempdir().unwrap();
    let slot = launch(&serve(&dir, backend.router())).await.unwrap();
    let older = axum::Router::new().route(
        "/v1/cloud/launches/capabilities",
        axum::routing::get(|| async { axum::Json(serde_json::json!({"launch_protocol": 1})) }),
    );
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, older);
    let error = fleet.reclaim(&slot.machine, AGENT).await.err().unwrap();
    assert!(
        error
            .to_string()
            .contains("does not renew a cloud node's claim yet"),
        "{error}"
    );
    assert_eq!(backend.node.script().claims.len(), 1, "nothing was claimed");
}

mod progress;
mod recovery;
