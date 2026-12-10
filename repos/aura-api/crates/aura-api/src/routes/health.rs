//! `GET /health` and `GET /health/ready`.

use crate::state::AppState;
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

/// Readiness: the database answers within [`PROBE_TIMEOUT`]; 200 when it
/// does, 503 otherwise. `uploads` says whether a Blob store is configured,
/// without calling it, and never changes the status: the other routes
/// serve without uploads. Sign-in is not probed: aura-api checks tokens
/// itself, with no service to wait on per request.
pub(super) async fn ready(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    let database = probe("database", state.accounts.ping()).await;
    let status = if database {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    let word = if database { "ok" } else { "unavailable" };
    let uploads = if state.uploads.is_some() {
        "configured"
    } else {
        "not configured"
    };
    let body = json!({
        "status": word,
        "database": word,
        "uploads": uploads,
    });
    (status, Json(body))
}

/// Whether `check` succeeds in time; a failure is logged with its cause.
async fn probe<E: std::fmt::Display>(
    name: &'static str,
    check: impl Future<Output = Result<(), E>>,
) -> bool {
    match tokio::time::timeout(PROBE_TIMEOUT, check).await {
        Ok(Ok(())) => true,
        Ok(Err(error)) => {
            tracing::warn!(dependency = name, %error, "readiness check failed");
            false
        }
        Err(_) => {
            tracing::warn!(dependency = name, "readiness check timed out");
            false
        }
    }
}
