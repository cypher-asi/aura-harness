//! A fake private Vercel Blob store: the `PUT` of the Blob API and the
//! `GET` of an object, as aura-api's [`BlobStore`] speaks them, kept in
//! memory and switchable to failing or hanging.

use aura_api::blob::BlobStore;
use aura_api::config::{BlobConfig, Secret};
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{post, put};
use axum::{Json, Router};
use reqwest::Url;
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The fake store's id and read-write token.
pub const STORE: &str = "Store01";
pub const TOKEN: &str = "vercel_blob_rw_Store01_fake-secret";

/// How the fake answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Works,
    Fails,
    Hangs,
}

/// What the fake keeps: objects by their URL path, the pathnames it was
/// asked to store, the URL paths it was asked to delete, and every
/// request it saw.
#[derive(Default)]
pub struct Kept {
    pub objects: HashMap<String, Vec<u8>>,
    pub pathnames: Vec<String>,
    pub deleted: Vec<String>,
    /// When set, the Blob API's `delete` answers 500.
    pub fail_deletes: bool,
    pub requests: usize,
}

#[derive(Clone)]
struct Fake {
    origin: String,
    mode: Mode,
    kept: Arc<Mutex<Kept>>,
}

pub struct FakeBlob {
    pub origin: String,
    pub kept: Arc<Mutex<Kept>>,
}

impl FakeBlob {
    pub async fn start(mode: Mode) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let kept = Arc::new(Mutex::new(Kept::default()));
        let fake = Fake {
            origin: origin.clone(),
            mode,
            kept: Arc::clone(&kept),
        };
        let app = Router::new()
            .route("/api/blob/", put(store))
            .route("/api/blob/delete", post(remove))
            .fallback(object)
            .layer(DefaultBodyLimit::disable())
            .with_state(fake);
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { origin, kept }
    }

    /// aura-api's Blob client pointed at this fake, giving up after `timeout`.
    pub fn store(&self, timeout: Duration) -> Arc<BlobStore> {
        let config = BlobConfig {
            read_write_token: Secret::new(TOKEN),
            store_id: STORE.to_string(),
            timeout,
        };
        let api = format!("{}/api/blob/", self.origin);
        let objects = format!("{}/", self.origin);
        Arc::new(BlobStore::with_urls(&config, &api, &objects).unwrap())
    }
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

fn vercel_error(status: StatusCode, code: &str) -> Response {
    (
        status,
        Json(json!({ "error": { "code": code, "message": "no" } })),
    )
        .into_response()
}

/// Whether a request carries the token and the private protocol's headers.
fn signed(headers: &HeaderMap) -> bool {
    header(headers, "authorization") == Some(&format!("Bearer {TOKEN}"))
}

fn protocol_ok(headers: &HeaderMap) -> bool {
    let id_ok = header(headers, "x-api-blob-request-id")
        .is_some_and(|id| id.starts_with(&format!("{STORE}:")));
    header(headers, "x-vercel-blob-store-id") == Some(STORE)
        && header(headers, "x-api-version") == Some("13")
        && header(headers, "x-api-blob-request-attempt") == Some("0")
        && id_ok
}

fn put_ok(headers: &HeaderMap) -> bool {
    protocol_ok(headers)
        && header(headers, "x-vercel-blob-access") == Some("private")
        && matches!(header(headers, "x-allow-overwrite"), Some("0" | "1"))
        && header(headers, "x-add-random-suffix") == Some("0")
        && header(headers, "x-content-type") == Some("application/octet-stream")
}

/// The Blob API's `PUT ?pathname=`: store the body, over another only
/// when overwriting is allowed.
async fn store(
    State(fake): State<Fake>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    fake.kept.lock().unwrap().requests += 1;
    match fake.mode {
        Mode::Fails => return vercel_error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
        Mode::Hangs => tokio::time::sleep(Duration::from_secs(30)).await,
        Mode::Works => {}
    }
    if !signed(&headers) {
        return vercel_error(StatusCode::FORBIDDEN, "forbidden");
    }
    if !put_ok(&headers) {
        return vercel_error(StatusCode::BAD_REQUEST, "bad_request");
    }
    let Some(pathname) = query.get("pathname") else {
        return vercel_error(StatusCode::BAD_REQUEST, "bad_request");
    };
    let mut url = Url::parse(&format!("{}/", fake.origin)).unwrap();
    url.path_segments_mut()
        .unwrap()
        .pop_if_empty()
        .extend(pathname.split('/'));
    let overwrite = header(&headers, "x-allow-overwrite") == Some("1");
    let mut kept = fake.kept.lock().unwrap();
    if !overwrite && kept.objects.contains_key(url.path()) {
        return vercel_error(StatusCode::BAD_REQUEST, "blob_already_exists");
    }
    kept.objects.insert(url.path().to_string(), body.to_vec());
    kept.pathnames.push(pathname.clone());
    Json(json!({ "url": url.as_str(), "pathname": pathname })).into_response()
}

/// The Blob API's `POST delete`: forget the objects at the URLs given,
/// which must be this store's.
async fn remove(
    State(fake): State<Fake>,
    headers: HeaderMap,
    Json(body): Json<serde_json::Value>,
) -> Response {
    fake.kept.lock().unwrap().requests += 1;
    if fake.mode == Mode::Fails || fake.kept.lock().unwrap().fail_deletes {
        return vercel_error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error");
    }
    if !signed(&headers) {
        return vercel_error(StatusCode::FORBIDDEN, "forbidden");
    }
    if !protocol_ok(&headers) {
        return vercel_error(StatusCode::BAD_REQUEST, "bad_request");
    }
    let Some(urls) = body["urls"].as_array() else {
        return vercel_error(StatusCode::BAD_REQUEST, "bad_request");
    };
    let mut kept = fake.kept.lock().unwrap();
    for url in urls {
        let Some(url) = url.as_str().and_then(|u| Url::parse(u).ok()) else {
            return vercel_error(StatusCode::BAD_REQUEST, "bad_request");
        };
        if !url.as_str().starts_with(&fake.origin) {
            return vercel_error(StatusCode::BAD_REQUEST, "bad_request");
        }
        kept.objects.remove(url.path());
        kept.deleted.push(url.path().to_string());
    }
    Json(json!({})).into_response()
}

/// An object's `GET` on the store's private host.
async fn object(State(fake): State<Fake>, uri: Uri, headers: HeaderMap) -> Response {
    fake.kept.lock().unwrap().requests += 1;
    if fake.mode == Mode::Fails {
        return vercel_error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error");
    }
    if !signed(&headers) {
        return vercel_error(StatusCode::FORBIDDEN, "forbidden");
    }
    match fake.kept.lock().unwrap().objects.get(uri.path()) {
        Some(bytes) => bytes.clone().into_response(),
        None => vercel_error(StatusCode::NOT_FOUND, "not_found"),
    }
}
