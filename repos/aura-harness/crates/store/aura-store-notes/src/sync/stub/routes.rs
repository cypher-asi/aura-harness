//! The stub's routes: `/api/v1` as textcat's handlers answer it, and
//! the Blob URLs it hands out.

use super::store::{Refusal, StubState};
use crate::sync::naming::is_device_id;
use crate::sync::wire::{CommitEntry, ObjectRef};
use axum::body::Bytes;
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Clone)]
struct Shared {
    state: Arc<Mutex<StubState>>,
    url: String,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, StubState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A refusal, answered as `{code, message}` (API routes) or a bare
/// status (Blob URLs).
enum Fail {
    Api(Refusal),
    Status(StatusCode),
}

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        match self {
            Self::Api(refusal) => refuse(refusal),
            Self::Status(status) => status.into_response(),
        }
    }
}

type Answer = Result<Response, Fail>;

pub(super) fn router(state: Arc<Mutex<StubState>>, url: String) -> Router {
    Router::new()
        .route("/api/v1/libraries", get(list).post(create))
        .route("/api/v1/libraries/{id}", delete(remove))
        .route("/api/v1/libraries/{id}/changes", get(changes))
        .route("/api/v1/libraries/{id}/commit", post(commit))
        .route("/api/v1/objects/upload-urls", post(upload_urls))
        .route("/api/v1/objects/download-urls", post(download_urls))
        .route("/blob/{hash}", put(put_blob).get(get_blob))
        .with_state(Shared { state, url })
}

fn refuse((status, code, message): Refusal) -> Response {
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let headers = [("cache-control", "private, no-store")];
    (
        status,
        headers,
        Json(json!({ "code": code, "message": message })),
    )
        .into_response()
}

fn ok(status: StatusCode, body: Value) -> Response {
    (status, [("cache-control", "private, no-store")], Json(body)).into_response()
}

/// The caller's token after checking it, with the call and its device
/// recorded.
fn owner(shared: &Shared, headers: &HeaderMap, call: String) -> Result<String, Fail> {
    let mut state = shared.lock();
    state.calls.push(call);
    let device = headers
        .get("x-textcat-device")
        .and_then(|v| v.to_str().ok())
        .filter(|id| is_device_id(id))
        .map(str::to_owned);
    state.devices.push(device);
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|token| state.tokens.contains(*token));
    token
        .map(str::to_owned)
        .ok_or_else(|| Fail::Api((401, "unauthorized", "sign in".into())))
}

fn parse<T: DeserializeOwned>(body: &Bytes) -> Result<T, Fail> {
    serde_json::from_slice(body).map_err(|e| Fail::Api((400, "invalid", format!("bad JSON: {e}"))))
}

async fn list(State(shared): State<Shared>, headers: HeaderMap) -> Answer {
    let owner = owner(&shared, &headers, "GET libraries".into())?;
    let libraries = shared.lock().list(&owner);
    Ok(ok(StatusCode::OK, json!({ "libraries": libraries })))
}

#[derive(Deserialize)]
struct NewLibrary {
    name: String,
}

async fn create(State(shared): State<Shared>, headers: HeaderMap, body: Bytes) -> Answer {
    let owner = owner(&shared, &headers, "POST libraries".into())?;
    let new: NewLibrary = parse(&body)?;
    let library = shared.lock().create(&owner, &new.name).map_err(Fail::Api)?;
    Ok(ok(StatusCode::CREATED, json!({ "library": library })))
}

async fn remove(
    State(shared): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Answer {
    let owner = owner(&shared, &headers, format!("DELETE libraries/{id}"))?;
    let mut state = shared.lock();
    state.library(&owner, &id).map_err(Fail::Api)?;
    state.libraries.remove(&id);
    Ok(ok(StatusCode::OK, json!({ "ok": true })))
}

/// `since` and `limit` from the query: digits only, defaults 0 and 1000.
fn feed_query(query: Option<&str>) -> Result<(u64, u64), Refusal> {
    let (mut since, mut limit) = (0, 1000);
    for pair in query
        .unwrap_or_default()
        .split('&')
        .filter(|p| !p.is_empty())
    {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let number = || {
            value
                .parse::<u64>()
                .ok()
                .filter(|_| value.bytes().all(|b| b.is_ascii_digit()))
                .ok_or((400, "invalid", format!("bad {key}")))
        };
        match key {
            "since" => since = number()?,
            "limit" => limit = number()?,
            _ => {}
        }
    }
    Ok((since, limit))
}

async fn changes(
    State(shared): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
) -> Answer {
    let call = format!("GET changes?{}", query.as_deref().unwrap_or_default());
    let owner = owner(&shared, &headers, call)?;
    let (since, limit) = feed_query(query.as_deref()).map_err(Fail::Api)?;
    let (entries, more) = shared
        .lock()
        .changes(&owner, &id, since, limit)
        .map_err(Fail::Api)?;
    let cursor = entries.last().map_or(since, |entry| entry.seq);
    Ok(ok(
        StatusCode::OK,
        json!({ "entries": entries, "cursor": cursor, "more": more }),
    ))
}

#[derive(Deserialize)]
struct CommitBody {
    entries: Vec<CommitEntry>,
    device: Option<Value>,
}

async fn commit(
    State(shared): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Answer {
    let owner = owner(&shared, &headers, "POST commit".into())?;
    let body: CommitBody = parse(&body)?;
    let mut state = shared.lock();
    if let Some(name) = body.device.as_ref().and_then(|d| d["name"].as_str()) {
        state.device_names.push(name.chars().take(80).collect());
    }
    let results = state
        .commit(&owner, &id, &body.entries)
        .map_err(Fail::Api)?;
    Ok(ok(StatusCode::OK, json!({ "results": results })))
}

#[derive(Deserialize)]
struct UploadBody {
    objects: Vec<ObjectRef>,
}

async fn upload_urls(State(shared): State<Shared>, headers: HeaderMap, body: Bytes) -> Answer {
    owner(&shared, &headers, "POST upload-urls".into())?;
    let body: UploadBody = parse(&body)?;
    let fresh = shared
        .lock()
        .upload_urls(&body.objects)
        .map_err(Fail::Api)?;
    let uploads: Vec<Value> = fresh
        .iter()
        .map(|object| {
            let hash = &object.sha256;
            json!({
                "sha256": hash,
                "url": format!("{}/blob/{hash}?sig=1", shared.url),
                "method": "PUT",
                "headers": { "x-stub-sig": hash },
            })
        })
        .collect();
    Ok(ok(StatusCode::OK, json!({ "uploads": uploads })))
}

#[derive(Deserialize)]
struct DownloadBody {
    hashes: Vec<String>,
}

async fn download_urls(State(shared): State<Shared>, headers: HeaderMap, body: Bytes) -> Answer {
    owner(&shared, &headers, "POST download-urls".into())?;
    let body: DownloadBody = parse(&body)?;
    shared
        .lock()
        .all_confirmed(&body.hashes)
        .map_err(Fail::Api)?;
    // Any order: reversed, so clients have to match by hash.
    let downloads: Vec<Value> = body
        .hashes
        .iter()
        .rev()
        .map(|hash| json!({ "sha256": hash, "url": format!("{}/blob/{hash}?sig=1", shared.url) }))
        .collect();
    Ok(ok(StatusCode::OK, json!({ "downloads": downloads })))
}

/// Blob URLs take no bearer.
fn presigned(headers: &HeaderMap) -> Result<(), Fail> {
    if headers.contains_key("authorization") {
        return Err(Fail::Status(StatusCode::BAD_REQUEST));
    }
    Ok(())
}

async fn put_blob(
    State(shared): State<Shared>,
    headers: HeaderMap,
    Path(hash): Path<String>,
    body: Bytes,
) -> Answer {
    presigned(&headers)?;
    let signed = headers.get("x-stub-sig").and_then(|v| v.to_str().ok()) == Some(hash.as_str());
    if !signed {
        return Err(Fail::Status(StatusCode::FORBIDDEN));
    }
    shared
        .lock()
        .put_blob(&hash, body.to_vec())
        .map_err(|_| Fail::Status(StatusCode::BAD_REQUEST))?;
    Ok(StatusCode::OK.into_response())
}

async fn get_blob(
    State(shared): State<Shared>,
    headers: HeaderMap,
    Path(hash): Path<String>,
) -> Answer {
    presigned(&headers)?;
    let bytes = shared.lock().blobs.get(&hash).cloned();
    bytes
        .map(IntoResponse::into_response)
        .ok_or(Fail::Status(StatusCode::NOT_FOUND))
}
