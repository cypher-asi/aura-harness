//! `GET /health` and `GET /health/ready`.

use crate::state::AppState;
use aura_db::DbError;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};
use std::future::Future;
use std::time::Duration;

/// Longest the readiness check waits for each dependency.
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// Liveness: the process is up and serving. It checks nothing else, so a
/// host's health check doesn't restart the service while the database is
/// down.
pub(super) async fn live() -> Json<Value> {
    Json(json!({
        "status": "ok",
        "service": "aura-api",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

/// Readiness: the database answers and a sign-in's queries run (aura-db's
/// schema is there and the role may use it), each within
/// [`PROBE_TIMEOUT`]; 200 when both do, 503 otherwise. `accounts` names
/// the step that failed (like `find the user`), never the database's
/// message. `uploads` says whether a Blob store is configured, without
/// calling it, and never changes the status. `role` says whether the
/// database role obeys row-level security (`obeys_rls`, `bypasses_rls`,
/// or `unknown` when it couldn't be read); a role that bypasses it fails
/// `accounts` too once aura-api refuses it
/// ([`crate::accounts::RlsPolicy`]). `launch` lists what a cloud VM launch
/// needs that the server can see without calling boxd (`docs/cloud-boot/`,
/// preflight); like `uploads`, it never changes the status. zauth is not probed: its
/// keys are cached, and an outage already answers 503 per request.
pub(super) async fn ready(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    let database = probe("database", state.accounts.ping()).await;
    let accounts = if database.is_ok() {
        probe("accounts", state.accounts.check_sign_in()).await
    } else {
        Err("not checked")
    };
    let role = if database.is_ok() {
        role(&state).await
    } else {
        "unknown"
    };
    let all = database.is_ok() && accounts.is_ok();
    let status = if all {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    let word = |ok: bool| if ok { "ok" } else { "unavailable" };
    let uploads = if state.uploads.is_some() {
        "configured"
    } else {
        "not configured"
    };
    let body = json!({
        "status": word(all),
        "database": word(database.is_ok()),
        "accounts": accounts.err().unwrap_or("ok"),
        "uploads": uploads,
        "role": role,
        "launch": launch(&state),
    });
    (status, Json(body))
}

/// The launch prerequisites the server holds itself: boxd's configuration
/// and the release store. Per-account ones (slot grants, the boxd key's
/// reach) are checked by each launch.
fn launch(state: &AppState) -> Value {
    let word = |present: bool| {
        if present {
            "configured"
        } else {
            "not configured"
        }
    };
    let cloud = state.cloud_hubs.is_some();
    let releases = state.uploads.is_some();
    json!({
        "status": if cloud && releases { "ready" } else { "not ready" },
        "cloud": word(cloud),
        "releases": word(releases),
    })
}

/// Whether the database role obeys row-level security, in a word.
async fn role(state: &AppState) -> &'static str {
    match tokio::time::timeout(PROBE_TIMEOUT, state.accounts.bypasses_rls()).await {
        Ok(Ok(Some(false))) => "obeys_rls",
        Ok(Ok(Some(true))) => "bypasses_rls",
        Ok(Ok(None)) | Ok(Err(_)) | Err(_) => "unknown",
    }
}

/// Whether `check` succeeds in time, else the step that failed; a
/// failure is logged with its cause.
async fn probe(
    name: &'static str,
    check: impl Future<Output = Result<(), DbError>>,
) -> Result<(), &'static str> {
    match tokio::time::timeout(PROBE_TIMEOUT, check).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => {
            tracing::warn!(dependency = name, %error, "readiness check failed");
            Err(step(&error))
        }
        Err(_) => {
            tracing::warn!(dependency = name, "readiness check timed out");
            Err("timed out")
        }
    }
}

/// What failed, in words that hold nothing from the database's answer.
const fn step(error: &DbError) -> &'static str {
    match error {
        DbError::Query { what, .. } | DbError::Timeout { what, .. } => what,
        DbError::Connect { .. } => "connect",
        _ => "query",
    }
}
