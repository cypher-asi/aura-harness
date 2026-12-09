//! The HTTP routes and the layers every request passes through.
//!
//! | Route | Auth | What |
//! |---|---|---|
//! | `GET /health` | none | Liveness: the process answers. |
//! | `GET /health/ready` | none | Readiness: the database and the gateway answer. |
//! | `POST /v1/sign-in` | bearer | The caller's tenant, made on first sign-in. |
//! | `GET /v1/me` | bearer | The caller's tenant, if they have signed in. |
//! | `/v1/devices...` | bearer | The device relay: desktops' states and commands for them ([`devices`]). |
//!
//! The uploads route (`BLOB_READ_WRITE_TOKEN`, `config::BlobConfig`) is
//! the next to come here, behind the same [`crate::auth::Caller`].

mod account;
pub mod devices;
mod health;

use crate::state::AppState;
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::routing::{get, post, put};
use axum::Router;
use std::time::Duration;
use tower_http::cors::CorsLayer;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

/// The largest request body accepted; the largest a route takes is a
/// device state (`devices::MAX_STATE_BYTES`).
const BODY_LIMIT: usize = 1024 * 1024;

/// How the router's layers are set.
#[derive(Debug, Clone)]
pub struct RouterOptions {
    /// Longest one request may take.
    pub request_timeout: Duration,
    /// Browser origins allowed to call; empty sends no CORS headers.
    pub cors_origins: Vec<String>,
}

/// Every route, with its layers, over `state`.
pub fn router(state: AppState, options: &RouterOptions) -> Router {
    let routes = Router::new()
        .route("/health", get(health::live))
        .route("/health/ready", get(health::ready))
        .route("/v1/sign-in", post(account::sign_in))
        .route("/v1/me", get(account::me))
        .route("/v1/devices", get(devices::list))
        .route(
            "/v1/devices/{device_id}",
            put(devices::publish).delete(devices::forget),
        )
        .route("/v1/devices/{device_id}/commands", get(devices::commands))
        .route(
            "/v1/devices/{device_id}/commands/{command_id}",
            put(devices::put_command).delete(devices::take_command),
        )
        .with_state(state)
        .layer(RequestBodyLimitLayer::new(BODY_LIMIT))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            options.request_timeout,
        ))
        .layer(TraceLayer::new_for_http());
    match cors(&options.cors_origins) {
        Some(cors) => routes.layer(cors),
        None => routes,
    }
}

/// CORS for the configured origins, or none without any.
fn cors(origins: &[String]) -> Option<CorsLayer> {
    let origins: Vec<HeaderValue> = origins
        .iter()
        .filter_map(|origin| HeaderValue::from_str(origin).ok())
        .collect();
    if origins.is_empty() {
        return None;
    }
    Some(
        CorsLayer::new()
            .allow_origin(origins)
            .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
            .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]),
    )
}
