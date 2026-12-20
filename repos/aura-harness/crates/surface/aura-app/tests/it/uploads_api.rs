//! The upload store against a fake aura-api: the durable copy of each
//! upload goes to aura-api signed in with the user's ZID token, comes
//! back on another computer, and stays the user's own. The fake keeps
//! aura-api's contract (`repos/aura-api/README.md`, Uploads): bearer
//! checked, image types or `application/octet-stream`, each user's
//! uploads apart.

// Test code: the fake's helpers may unwrap.
#![allow(clippy::unwrap_used)]

use aura_core_types::attachments::AttachmentKind;
use aura_exec_tools::uploads::{
    ApiCopy, NewAttachment, SignIn, UploadApi, UploadData, UploadError, UploadStore,
};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::put;
use axum::{Json, Router};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use zeroize::Zeroizing;

const ALICE: &str = "alice-token";
const BOB: &str = "bob-token";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nimage";

/// What the fake aura-api keeps: bytes by (user, upload id, name), and
/// the content types it was sent.
#[derive(Default)]
struct Kept {
    objects: HashMap<(String, String, String), Vec<u8>>,
    content_types: Vec<String>,
}

type Shared = Arc<Mutex<Kept>>;

fn error(status: StatusCode, code: &str) -> Response {
    let body = json!({ "error": { "code": code, "message": code.to_lowercase() } });
    (status, Json(body)).into_response()
}

fn user(headers: &HeaderMap) -> Option<String> {
    let bearer = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    match bearer.strip_prefix("Bearer ")? {
        ALICE => Some("alice".to_string()),
        BOB => Some("bob".to_string()),
        _ => None,
    }
}

async fn upload(
    State(kept): State<Shared>,
    Path((id, name)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(user) = user(&headers) else {
        return error(StatusCode::UNAUTHORIZED, "UNAUTHORIZED");
    };
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let allowed = ["image/png", "image/jpeg", "image/gif", "image/webp"];
    if content_type != "application/octet-stream" && !allowed.contains(&content_type.as_str()) {
        return error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "UNSUPPORTED_MEDIA_TYPE");
    }
    let mut kept = kept.lock().unwrap();
    kept.content_types.push(content_type.clone());
    let bytes = body.len();
    kept.objects
        .insert((user, id.clone(), name.clone()), body.to_vec());
    let receipt =
        json!({ "upload_id": id, "name": name, "bytes": bytes, "content_type": content_type });
    (StatusCode::CREATED, Json(receipt)).into_response()
}

async fn download(
    State(kept): State<Shared>,
    Path((id, name)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let Some(user) = user(&headers) else {
        return error(StatusCode::UNAUTHORIZED, "UNAUTHORIZED");
    };
    match kept.lock().unwrap().objects.get(&(user, id, name)) {
        Some(bytes) => bytes.clone().into_response(),
        None => error(StatusCode::NOT_FOUND, "NOT_FOUND"),
    }
}

/// A fake aura-api on a free local port: its origin and what it keeps.
async fn fake_aura_api() -> (String, Shared) {
    let kept = Shared::default();
    let app = Router::new()
        .route("/v1/uploads/{id}/{name}", put(upload).get(download))
        .with_state(Arc::clone(&kept));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (origin, kept)
}

struct Token(Option<&'static str>);

#[async_trait::async_trait]
impl SignIn for Token {
    async fn bearer(&self) -> Option<Zeroizing<String>> {
        self.0.map(|token| Zeroizing::new(token.to_string()))
    }
}

fn store(root: &std::path::Path, origin: &str, token: Option<&'static str>) -> UploadStore {
    let api = UploadApi::new(origin, Arc::new(Token(token))).unwrap();
    UploadStore::new(root).with_api(Some(api))
}

fn attachments() -> [NewAttachment<'static>; 2] {
    [
        NewAttachment {
            name: "screen shot.png",
            media_type: "image/png",
            kind: AttachmentKind::Image,
            label: 1,
            data: UploadData::Bytes(PNG),
        },
        NewAttachment {
            name: "notes.md",
            media_type: "text/markdown",
            kind: AttachmentKind::File,
            label: 2,
            data: UploadData::Bytes(b"# notes"),
        },
    ]
}

#[tokio::test]
async fn uploads_round_trip_through_aura_api_and_stay_the_users_own() {
    let (origin, kept) = fake_aura_api().await;
    let here = tempfile::tempdir().unwrap();
    let alice = store(here.path(), &origin, Some(ALICE));
    let picked = attachments();
    let refs = alice.stage_all(1, &picked).await.unwrap();
    let data: Vec<&[u8]> = vec![PNG, b"# notes"];

    assert_eq!(
        alice.copy_to_api(&refs, &data).await.unwrap(),
        ApiCopy::Stored
    );
    assert_eq!(
        kept.lock().unwrap().content_types,
        ["image/png", "application/octet-stream"]
    );

    let elsewhere = tempfile::tempdir().unwrap();
    let alice_elsewhere = store(elsewhere.path(), &origin, Some(ALICE));
    assert_eq!(alice_elsewhere.read(&refs[0]).await.unwrap(), PNG);
    assert_eq!(alice_elsewhere.read(&refs[1]).await.unwrap(), b"# notes");
    alice_elsewhere.ensure_durable(&refs[0]).await.unwrap();

    let other = tempfile::tempdir().unwrap();
    let bob = store(other.path(), &origin, Some(BOB));
    assert!(bob.read(&refs[0]).await.is_err(), "bob can't read alice's");
}

#[tokio::test]
async fn a_refused_sign_in_is_a_clear_401() {
    let (origin, kept) = fake_aura_api().await;
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path(), &origin, Some("expired-token"));
    let picked = attachments();
    let refs = store.stage_all(1, &picked[..1]).await.unwrap();

    let error = store.copy_to_api(&refs, &[PNG]).await.unwrap_err();

    assert!(matches!(error, UploadError::ApiUnauthorized), "{error}");
    assert!(error.to_string().contains("HTTP 401"), "{error}");
    assert!(!error.to_string().contains("expired-token"));
    assert!(kept.lock().unwrap().objects.is_empty());
}

#[tokio::test]
async fn an_unreachable_aura_api_names_its_url_and_the_local_copy_serves() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path(), &origin, Some(ALICE));
    let picked = attachments();
    let refs = store.stage_all(1, &picked[..1]).await.unwrap();

    let error = store.copy_to_api(&refs, &[PNG]).await.unwrap_err();

    assert!(
        error
            .to_string()
            .starts_with(&format!("aura-api at {origin} could not be reached")),
        "{error}"
    );
    assert_eq!(store.read(&refs[0]).await.unwrap(), PNG);
    store.ensure_durable(&refs[0]).await.unwrap();
}

#[tokio::test]
async fn without_a_sign_in_nothing_leaves_this_computer() {
    let (origin, kept) = fake_aura_api().await;
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path(), &origin, None);
    let picked = attachments();
    let refs = store.stage_all(1, &picked[..1]).await.unwrap();

    assert_eq!(
        store.copy_to_api(&refs, &[PNG]).await.unwrap(),
        ApiCopy::NotSignedIn
    );
    assert!(kept.lock().unwrap().content_types.is_empty());
    assert_eq!(store.read(&refs[0]).await.unwrap(), PNG);
}
