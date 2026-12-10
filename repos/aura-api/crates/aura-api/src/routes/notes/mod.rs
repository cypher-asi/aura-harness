//! The notes routes (see [`crate::notes`]): each signed-in user's synced
//! Notes.
//!
//! | Route | What |
//! |---|---|
//! | `GET /v1/notes/libraries` | Every library, by name. |
//! | `POST /v1/notes/libraries` | The library called `name`, made when there is none. |
//! | `GET /v1/notes/libraries/{library_id}/changes` | Files written after `since`, oldest first. |
//! | `POST /v1/notes/libraries/{library_id}/commit` | A device's changes, all or nothing. |
//! | `POST /v1/notes/objects/missing` | Which contents aren't stored yet. |
//! | `PUT /v1/notes/objects/{sha256}` | Keep contents, named by their hash. |
//! | `GET /v1/notes/objects/{sha256}` | Contents the caller keeps. |
//!
//! All need a zauth bearer; the caller's account is made on first use as
//! `POST /v1/sign-in` makes it. Another user's library or contents is 404,
//! as one that doesn't exist. Every answer is `Cache-Control: no-store`.

mod error;
mod objects;

pub use error::NotesError;
pub(super) use objects::{get_object, missing, put_object};

use crate::auth::Caller;
use crate::blob::BlobError;
use crate::error::ApiError;
use crate::notes::{object_key, LibraryName, NotePath, Remover, Sha256, MAX_ITEMS, PAGE_MAX};
use crate::notes::{EMPTY_SHA256, SWEEP_GRACE};
use crate::state::AppState;
use async_trait::async_trait;
use aura_db::{NoteChange, NoteCommit, NoteFile, NoteLibrary, Tenant, Uuid};
use axum::body::Bytes;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// A library as the routes show it.
#[derive(Debug, Serialize)]
struct LibraryOut {
    library_id: Uuid,
    name: String,
    created_at_ms: i64,
}

impl From<NoteLibrary> for LibraryOut {
    fn from(library: NoteLibrary) -> Self {
        Self {
            library_id: library.library_id,
            name: library.name,
            created_at_ms: library.created_at_ms,
        }
    }
}

/// A file as the routes show it; a deletion has no `sha256`.
#[derive(Debug, Serialize)]
struct FileOut {
    path: String,
    sha256: Option<String>,
    size: u64,
    version: u32,
    deleted: bool,
    seq: u64,
    updated_at_ms: i64,
}

impl From<NoteFile> for FileOut {
    fn from(file: NoteFile) -> Self {
        Self {
            deleted: file.sha256.is_none(),
            path: file.path,
            sha256: file.sha256,
            size: u64::try_from(file.size).unwrap_or(0),
            version: u32::try_from(file.version).unwrap_or(0),
            seq: u64::try_from(file.seq).unwrap_or(0),
            updated_at_ms: file.updated_at_ms,
        }
    }
}

/// What a commit did with one entry.
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum ResultOut {
    Ok {
        path: String,
        version: u32,
        seq: u64,
    },
    Conflict {
        path: String,
        current: Option<FileOut>,
    },
    MissingObject {
        path: String,
    },
}

impl From<NoteCommit> for ResultOut {
    fn from(result: NoteCommit) -> Self {
        match result {
            NoteCommit::Committed { path, version, seq } => Self::Ok {
                path,
                version: u32::try_from(version).unwrap_or(0),
                seq: u64::try_from(seq).unwrap_or(0),
            },
            NoteCommit::Conflict { path, current } => Self::Conflict {
                path,
                current: current.map(FileOut::from),
            },
            NoteCommit::MissingObject { path } => Self::MissingObject { path },
        }
    }
}

#[derive(Deserialize)]
struct NewLibrary {
    name: String,
}

/// The query of a changes request.
#[derive(Deserialize)]
pub(super) struct ChangesQuery {
    since: Option<u64>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct CommitBody {
    entries: Vec<EntryIn>,
}

/// One change sent to commit: new contents, or `deleted`.
#[derive(Deserialize)]
struct EntryIn {
    path: String,
    base_version: u32,
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    deleted: bool,
}

/// Every library: `{"libraries":[{"library_id","name","created_at_ms"}]}`.
pub(super) async fn libraries(
    State(state): State<AppState>,
    caller: Caller,
) -> Result<Response, NotesError> {
    let tenant = tenant(&state, &caller).await?;
    let all: Vec<LibraryOut> = state
        .notes
        .libraries(tenant)
        .await?
        .into_iter()
        .map(LibraryOut::from)
        .collect();
    Ok(private(
        StatusCode::OK,
        &serde_json::json!({ "libraries": all }),
    ))
}

/// The library called `name`: 200 when it was there, 201 when made.
pub(super) async fn create_library(
    State(state): State<AppState>,
    caller: Caller,
    body: Bytes,
) -> Result<Response, NotesError> {
    let new: NewLibrary = json_body(&body)?;
    let name = LibraryName::parse(&new.name).map_err(NotesError::invalid)?;
    let tenant = tenant(&state, &caller).await?;
    let (library, made) = state.notes.ensure_library(tenant, &name).await?;
    let status = if made {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    let body = serde_json::json!({ "library": LibraryOut::from(library) });
    Ok(private(status, &body))
}

/// Files of the library written after `since` (0 by default), at most
/// `limit` (1 to 1000, 1000 by default):
/// `{"entries":[...],"cursor","more"}`, `cursor` being the last entry's
/// `seq`, or `since` when there is none.
pub(super) async fn changes(
    State(state): State<AppState>,
    caller: Caller,
    Path(library_id): Path<String>,
    query: Result<Query<ChangesQuery>, QueryRejection>,
) -> Result<Response, NotesError> {
    let library = library_id_of(&library_id)?;
    let Query(query) =
        query.map_err(|_| NotesError::invalid("since and limit must be whole numbers"))?;
    let since = query.since.unwrap_or(0);
    let limit = query.limit.unwrap_or(PAGE_MAX);
    if !(1..=PAGE_MAX).contains(&limit) {
        return Err(NotesError::invalid("limit must be 1 to 1000"));
    }
    let tenant = tenant(&state, &caller).await?;
    let since_db = i64::try_from(since).unwrap_or(i64::MAX);
    let page = state
        .notes
        .changes(tenant, library, since_db, limit)
        .await?
        .ok_or(ApiError::NotFound("no such library"))?;
    let entries: Vec<FileOut> = page.files.into_iter().map(FileOut::from).collect();
    let cursor = entries.last().map_or(since, |entry| entry.seq);
    let body = serde_json::json!({ "entries": entries, "cursor": cursor, "more": page.more });
    Ok(private(StatusCode::OK, &body))
}

/// Commit a device's changes to the library, all or nothing, each over
/// the version it names: `{"results":[{"path","status",...}]}`, in order.
/// Afterwards, contents no file names any more are swept (best-effort).
pub(super) async fn commit(
    State(state): State<AppState>,
    caller: Caller,
    Path(library_id): Path<String>,
    body: Bytes,
) -> Result<Response, NotesError> {
    let library = library_id_of(&library_id)?;
    let body: CommitBody = json_body(&body)?;
    let changes = changes_of(body.entries)?;
    let tenant = tenant(&state, &caller).await?;
    let results = state
        .notes
        .commit(tenant, library, &changes)
        .await?
        .ok_or(ApiError::NotFound("no such library"))?;
    let wrote = results
        .iter()
        .any(|r| matches!(r, NoteCommit::Committed { seq, .. } if *seq > 0));
    if wrote {
        sweep(&state, &caller, tenant).await;
    }
    let results: Vec<ResultOut> = results.into_iter().map(ResultOut::from).collect();
    Ok(private(
        StatusCode::OK,
        &serde_json::json!({ "results": results }),
    ))
}

/// The entries checked: at most [`MAX_ITEMS`], each path once, each
/// either contents or a deletion.
fn changes_of(entries: Vec<EntryIn>) -> Result<Vec<NoteChange>, NotesError> {
    if entries.len() > MAX_ITEMS {
        return Err(NotesError::invalid("at most 200 entries per commit"));
    }
    let mut seen = HashSet::new();
    let mut changes = Vec::with_capacity(entries.len());
    for entry in entries {
        let path = NotePath::parse(&entry.path).map_err(NotesError::invalid)?;
        if !seen.insert(path.clone()) {
            return Err(NotesError::invalid("a path is in the commit twice"));
        }
        let sha256 = match (entry.sha256, entry.deleted) {
            (Some(hash), false) => Some(Sha256::parse(&hash).map_err(NotesError::invalid)?),
            (None, true) => None,
            _ => {
                let why = "each entry has a sha256 or is deleted, not both";
                return Err(NotesError::invalid(why));
            }
        };
        let base_version = i32::try_from(entry.base_version)
            .map_err(|_| NotesError::invalid("base_version is too large"))?;
        changes.push(NoteChange {
            path: path.as_str().to_string(),
            base_version,
            sha256: sha256.map(|h| h.as_str().to_string()),
        });
    }
    Ok(changes)
}

/// Removes a user's note contents from the Blob store.
struct BlobRemover<'a> {
    state: &'a AppState,
    caller: &'a Caller,
}

#[async_trait]
impl Remover for BlobRemover<'_> {
    async fn remove(&self, hashes: &[String]) -> Result<(), BlobError> {
        let Some(store) = &self.state.uploads else {
            return Err(BlobError::Setup("no Blob store"));
        };
        let keys: Vec<String> = hashes
            .iter()
            .filter(|hash| hash.as_str() != EMPTY_SHA256)
            .map(|hash| object_key(&self.caller.user, hash))
            .collect();
        store.delete(&keys).await
    }
}

/// Sweep the caller's unused contents; a failure is logged and left for
/// the next commit.
async fn sweep(state: &AppState, caller: &Caller, tenant: Tenant) {
    if state.uploads.is_none() {
        return;
    }
    let remover = BlobRemover { state, caller };
    match state.notes.sweep(tenant, SWEEP_GRACE, &remover).await {
        Ok(0) => {}
        Ok(swept) => tracing::info!(swept, "unused note contents removed"),
        Err(error) => tracing::warn!(%error, "sweeping unused note contents failed"),
    }
}

/// The caller's tenant, made on their first request as a sign-in makes it.
async fn tenant(state: &AppState, caller: &Caller) -> Result<Tenant, ApiError> {
    Ok(state.accounts.sign_in(&caller.user).await?)
}

fn library_id_of(text: &str) -> Result<Uuid, NotesError> {
    Uuid::parse_str(text).map_err(|_| NotesError::invalid("library_id is not a UUID"))
}

/// `body` as JSON of `T`.
fn json_body<T: DeserializeOwned>(body: &Bytes) -> Result<T, NotesError> {
    serde_json::from_slice(body).map_err(|e| NotesError::invalid(format!("the body: {e}")))
}

/// A per-user JSON answer, which no cache may keep.
fn private(status: StatusCode, body: &serde_json::Value) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}
