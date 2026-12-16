//! The notes routes against the stub zauth, an in-memory database and a
//! fake private Blob store: sign-in, libraries, commits and the feed,
//! contents, limits, the sweep, and one user never reaching another's
//! notes.

mod commits;
mod isolation;
mod objects;

use crate::fake_blob::{FakeBlob, Mode};
use crate::support::{FakeAccounts, StubZauth, GOOD_TOKEN};
use aura_api::accounts::Accounts;
use aura_api::auth::Authenticator;
use aura_api::blob::BlobStore;
use aura_api::devices::MemoryDevices;
use aura_api::notes::{MemoryNotes, Notes, Sha256};
use aura_api::routes::{router, RouterOptions};
use aura_api::state::AppState;
use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;

/// The app and what it is wired to.
pub(super) struct Fixture {
    pub app: Router,
    pub blob: FakeBlob,
    pub notes: Arc<MemoryNotes>,
    pub accounts: Arc<FakeAccounts>,
}

/// The app taking contents up to `file_limit`, with a Blob store or none.
/// Sweeps take unused contents at once.
pub(super) async fn fixture_with(file_limit: usize, with_blob: bool) -> Fixture {
    let zauth = StubZauth::start().await;
    let blob = FakeBlob::start(Mode::Works).await;
    let notes = Arc::new(MemoryNotes::with_sweep_grace(Duration::ZERO));
    let accounts = Arc::new(FakeAccounts::default());
    let uploads: Option<Arc<BlobStore>> = with_blob.then(|| blob.store(Duration::from_secs(5)));
    let state = AppState {
        authenticator: Arc::new(Authenticator::new(
            Box::new(zauth.identity()),
            Duration::from_secs(60),
        )),
        accounts: Arc::clone(&accounts) as Arc<dyn Accounts>,
        devices: Arc::new(MemoryDevices::default()),
        hubs: Arc::new(aura_api::hubs::MemoryHubs::default()),
        grants: Arc::new(aura_api::hub_auth::MemoryHubGrants::default()),
        records: Arc::new(aura_api::hub_records::MemoryHubRecords::default()),
        hub_auth: Arc::new(aura_api::hub_auth::HubAuth::new(
            None,
            "https://api.aura.test",
        )),
        notes: Arc::clone(&notes) as Arc<dyn Notes>,
        uploads,
        file_limit,
        cloud_hubs: None,
        runner_pool: None,
        runner: None,
        github_links: Arc::new(aura_api::github::MemoryGithubLinks::default()),
        github: None,
    };
    let options = RouterOptions {
        request_timeout: Duration::from_secs(10),
        cors_origins: Vec::new(),
    };
    Fixture {
        app: router(state, &options),
        blob,
        notes,
        accounts,
    }
}

pub(super) async fn fixture() -> Fixture {
    fixture_with(aura_api::uploads::FILE_LIMIT, true).await
}

/// The answer to `method uri` with an optional token and body: status,
/// `Cache-Control` and body bytes.
pub(super) async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Vec<u8>>,
) -> (StatusCode, Option<String>, Vec<u8>) {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let body = body.map_or_else(Body::empty, Body::from);
    let response = app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let cache = response
        .headers()
        .get(header::CACHE_CONTROL)
        .map(|v| v.to_str().unwrap().to_string());
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 32 << 20)
        .await
        .unwrap();
    (status, cache, bytes.to_vec())
}

/// `method uri` with a JSON body, as `token`; the status and JSON answer.
pub(super) async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let body = body.map(|b| b.to_string().into_bytes());
    let (status, _, bytes) = send(app, method, uri, Some(token), body).await;
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

pub(super) fn sha(bytes: &[u8]) -> String {
    Sha256::of(bytes).as_str().to_string()
}

pub(super) fn object_uri(bytes: &[u8]) -> String {
    format!("/v1/notes/objects/{}", sha(bytes))
}

/// Keep `bytes` as `token`'s contents; the status and error code.
pub(super) async fn put_object(app: &Router, token: &str, bytes: &[u8]) -> (StatusCode, String) {
    let uri = object_uri(bytes);
    let (status, _, body) = send(app, "PUT", &uri, Some(token), Some(bytes.to_vec())).await;
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    (status, code(&body).to_string())
}

/// `token`'s contents named for `bytes`: the status and bytes.
pub(super) async fn get_object(app: &Router, token: &str, bytes: &[u8]) -> (StatusCode, Vec<u8>) {
    let (status, _, body) = send(app, "GET", &object_uri(bytes), Some(token), None).await;
    (status, body)
}

/// A library called `name` of `token`'s; its id.
pub(super) async fn library(app: &Router, token: &str, name: &str) -> String {
    let body = json!({ "name": name });
    let (_, made) = call(app, "POST", "/v1/notes/libraries", token, Some(body)).await;
    made["library"]["library_id"].as_str().unwrap().to_string()
}

pub(super) async fn commit(
    app: &Router,
    token: &str,
    library: &str,
    entries: Value,
) -> (StatusCode, Value) {
    let uri = format!("/v1/notes/libraries/{library}/commit");
    call(
        app,
        "POST",
        &uri,
        token,
        Some(json!({ "entries": entries })),
    )
    .await
}

pub(super) async fn changes(
    app: &Router,
    token: &str,
    library: &str,
    query: &str,
) -> (StatusCode, Value) {
    let uri = format!("/v1/notes/libraries/{library}/changes{query}");
    call(app, "GET", &uri, token, None).await
}

pub(super) fn code(body: &Value) -> &str {
    body["error"]["code"].as_str().unwrap_or_default()
}

/// One entry putting `bytes` at `path` over `base_version`.
pub(super) fn upload(path: &str, base_version: u32, bytes: &[u8]) -> Value {
    json!({ "path": path, "base_version": base_version, "sha256": sha(bytes) })
}

/// One entry deleting `path` over `base_version`.
pub(super) fn deletion(path: &str, base_version: u32) -> Value {
    json!({ "path": path, "base_version": base_version, "deleted": true })
}

#[tokio::test]
async fn every_notes_route_needs_a_sign_in() {
    let fx = fixture().await;
    let id = "0190a6c0-0000-7000-8000-000000000001";
    let object = object_uri(b"x");
    for (method, uri) in [
        ("GET", "/v1/notes/libraries".to_string()),
        ("POST", "/v1/notes/libraries".to_string()),
        ("GET", format!("/v1/notes/libraries/{id}/changes")),
        ("POST", format!("/v1/notes/libraries/{id}/commit")),
        ("POST", "/v1/notes/objects/missing".to_string()),
        ("PUT", object.clone()),
        ("GET", object.clone()),
    ] {
        for token in [None, Some("not-a-token")] {
            let (status, _, _) = send(&fx.app, method, &uri, token, Some(b"x".to_vec())).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri} {token:?}");
        }
    }
    assert!(fx.blob.kept.lock().unwrap().objects.is_empty());
}

#[tokio::test]
async fn libraries_are_found_or_made_by_name() {
    let fx = fixture().await;
    let create = |name: &str| {
        let body = json!({ "name": name });
        call(
            &fx.app,
            "POST",
            "/v1/notes/libraries",
            GOOD_TOKEN,
            Some(body),
        )
    };
    let (status, made) = create("  Notes ").await;
    assert_eq!(
        (status, &made["library"]["name"]),
        (StatusCode::CREATED, &json!("Notes"))
    );
    let (status, again) = create("Notes").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        again["library"]["library_id"],
        made["library"]["library_id"]
    );

    let (_, cache, bytes) = send(
        &fx.app,
        "GET",
        "/v1/notes/libraries",
        Some(GOOD_TOKEN),
        None,
    )
    .await;
    assert_eq!(cache.as_deref(), Some("no-store"));
    let all: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(all["libraries"].as_array().unwrap().len(), 1);

    for bad in ["a/b", "", ".."] {
        let (status, body) = create(bad).await;
        let got = (status, code(&body));
        assert_eq!(got, (StatusCode::BAD_REQUEST, "INVALID_REQUEST"), "{bad:?}");
    }
}
