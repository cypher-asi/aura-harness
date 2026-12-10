//! The stub's routes: aura-api's `/v1/notes`, as its handlers answer
//! them.

use super::store::{Refusal, StubState};
use crate::sync::wire::CommitEntry;
use axum::body::Bytes;
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Clone)]
struct Shared {
    state: Arc<Mutex<StubState>>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, StubState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A refusal, answered as `{"error":{"code","message"}}`.
struct Fail(Refusal);

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        let (status, code, message) = self.0;
        let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let body = json!({ "error": { "code": code, "message": message } });
        (status, [("cache-control", "no-store")], Json(body)).into_response()
    }
}

type Answer = Result<Response, Fail>;

pub(super) fn router(state: Arc<Mutex<StubState>>) -> Router {
    Router::new()
        .route("/v1/notes/libraries", get(list).post(create))
        .route("/v1/notes/libraries/{id}/changes", get(changes))
        .route("/v1/notes/libraries/{id}/commit", post(commit))
        .route("/v1/notes/objects/missing", post(missing))
        .route(
            "/v1/notes/objects/{hash}",
            axum::routing::put(put_object).get(get_object),
        )
        .with_state(Shared { state })
}

fn ok(status: StatusCode, body: &Value) -> Response {
    (status, [("cache-control", "no-store")], Json(body)).into_response()
}

/// The caller, by their token, after checking it, with the call recorded.
fn owner(shared: &Shared, headers: &HeaderMap, call: String) -> Result<String, Fail> {
    let mut state = shared.lock();
    state.calls.push(call);
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|token| state.tokens.contains(*token));
    token
        .map(str::to_owned)
        .ok_or_else(|| Fail((401, "UNAUTHORIZED", "sign in".into())))
}

fn parse<T: DeserializeOwned>(body: &Bytes) -> Result<T, Fail> {
    serde_json::from_slice(body)
        .map_err(|e| Fail((400, "INVALID_REQUEST", format!("the body: {e}"))))
}

async fn list(State(shared): State<Shared>, headers: HeaderMap) -> Answer {
    let owner = owner(&shared, &headers, "GET libraries".into())?;
    let libraries = shared.lock().list(&owner);
    Ok(ok(StatusCode::OK, &json!({ "libraries": libraries })))
}

#[derive(Deserialize)]
struct NewLibrary {
    name: String,
}

async fn create(State(shared): State<Shared>, headers: HeaderMap, body: Bytes) -> Answer {
    let owner = owner(&shared, &headers, "POST libraries".into())?;
    let new: NewLibrary = parse(&body)?;
    let (library, made) = shared.lock().ensure(&owner, &new.name).map_err(Fail)?;
    let status = if made {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok(ok(status, &json!({ "library": library })))
}

/// `since` and `limit` from the query: digits only, defaults 0 and 1000,
/// a limit of 1 to 1000.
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
                .ok_or((400, "INVALID_REQUEST", format!("bad {key}")))
        };
        match key {
            "since" => since = number()?,
            "limit" => limit = number()?,
            _ => {}
        }
    }
    if !(1..=1000).contains(&limit) {
        return Err((400, "INVALID_REQUEST", "limit must be 1 to 1000".into()));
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
    let (since, limit) = feed_query(query.as_deref()).map_err(Fail)?;
    let (entries, more) = shared
        .lock()
        .changes(&owner, &id, since, limit)
        .map_err(Fail)?;
    let cursor = entries.last().map_or(since, |entry| entry.seq);
    let body = json!({ "entries": entries, "cursor": cursor, "more": more });
    Ok(ok(StatusCode::OK, &body))
}

#[derive(Deserialize)]
struct CommitBody {
    entries: Vec<CommitEntry>,
}

async fn commit(
    State(shared): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Answer {
    let owner = owner(&shared, &headers, "POST commit".into())?;
    let body: CommitBody = parse(&body)?;
    let results = shared
        .lock()
        .commit(&owner, &id, &body.entries)
        .map_err(Fail)?;
    Ok(ok(StatusCode::OK, &json!({ "results": results })))
}

#[derive(Deserialize)]
struct Hashes {
    hashes: Vec<String>,
}

async fn missing(State(shared): State<Shared>, headers: HeaderMap, body: Bytes) -> Answer {
    let owner = owner(&shared, &headers, "POST missing".into())?;
    let body: Hashes = parse(&body)?;
    let missing = shared.lock().missing(&owner, &body.hashes).map_err(Fail)?;
    Ok(ok(StatusCode::OK, &json!({ "missing": missing })))
}

async fn put_object(
    State(shared): State<Shared>,
    headers: HeaderMap,
    Path(hash): Path<String>,
    body: Bytes,
) -> Answer {
    let owner = owner(&shared, &headers, "PUT object".into())?;
    let size = body.len();
    let made = shared
        .lock()
        .put_object(&owner, &hash, body.to_vec())
        .map_err(Fail)?;
    let status = if made {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok(ok(status, &json!({ "sha256": hash, "size": size })))
}

async fn get_object(
    State(shared): State<Shared>,
    headers: HeaderMap,
    Path(hash): Path<String>,
) -> Answer {
    let owner = owner(&shared, &headers, "GET object".into())?;
    let bytes = shared.lock().objects.get(&(owner, hash)).cloned();
    bytes
        .map(IntoResponse::into_response)
        .ok_or_else(|| Fail((404, "NOT_FOUND", "no such contents".into())))
}
