//! The HTTP routes and the layers every request passes through.
//!
//! | Route | Auth | What |
//! |---|---|---|
//! | `GET /health` | none | Liveness: the process answers. |
//! | `GET /health/ready` | none | Readiness: the database answers. |
//! | `POST /v1/sign-in` | bearer | The caller's tenant, made on first sign-in. |
//! | `GET /v1/me` | bearer | The caller's tenant, if they have signed in. |
//! | `/v1/hub...` | bearer | Where the caller's hub is ([`hub`]); the heartbeat takes a hub token too. |
//! | `/v1/hub/cloud/runner` | owner cloud hub (`hub:runner-follow`) | Follow an enrolled writer and submit pushed work. |
//! | `/v1/cloud/launches` and account agent actions on `/v1/cloud/vms` | bearer or marked owner cloud hub (`hub:agent-launch`) | Agent launches, claims and account VM operations. Launch capabilities are public. |
//! | `/v1/hub/cloud` | bearer | The caller's cloud hub, made in Aura's boxd account ([`cloud_hub`]). |
//! | `/v1/hub/grants...` | bearer | Hub grants (`hub_grants`). |
//! | `POST /v1/hub/token` | hub assertion | A hub token for a granted hub (`hub_grants`). |
//! | `POST /v1/hub/gateway-token` | hub token (`hub:gateway`) | A model-gateway token for one of the hub's agents ([`hub_gateway`]). |
//! | `POST /v1/hub/records/{op}` | hub token (`hub:records`) | A cloud hub's record copy (`hub_records`). |
//! | `GET /.well-known/jwks.json` | none | aura-api's hub-token key. |
//! | `/v1/devices...` | bearer | The device relay: desktops' states and commands for them ([`devices`]). |
//! | `PUT /v1/uploads/{upload_id}/{name}` | bearer | Keep an upload in the private Blob store. |
//! | `GET /v1/uploads/{upload_id}/{name}` | bearer | One of the caller's uploads. |
//! | `DELETE /v1/uploads/{upload_id}/{name}` | bearer | Delete one of the caller's uploads (204, there or not). |
//! | `/v1/uploads/{upload_id}/{name}/parts/{part}`, `.../manifest` | bearer | PUT or GET parts and their manifest. |
//! | `/v1/media/{media_id}/{name}...` | bearer | The caller's generated media, as parts and a manifest (`media`). |
//! | `/v1/notes/...` | bearer | The caller's synced Notes ([`notes`]). |
//! | `GET /v1/github/app` | none | Aura's GitHub App ([`github`]). |
//! | `POST /v1/github/connect` | bearer | Links to connect the caller's GitHub account. |
//! | `GET /v1/github/callback` | browser, signed state | GitHub's redirect: the confirm page. |
//! | `POST /v1/github/confirm` | browser, signed form | Keeps the GitHub link. |
//! | `GET /v1/github/connections` | bearer or hub token (`hub:github`) | The caller's GitHub link. |
//! | `DELETE /v1/github/connections` | bearer | Forget it. |
//! | `POST /v1/github/token` | bearer or hub token (`hub:github`) | A one-repository GitHub token, checked live. |
//! | `POST /v1/github/protect` | bearer | The merge queue's ruleset on a branch. |
//!
//! "bearer" is a ZID access token ([`crate::auth::Caller`]); a hub token
//! (`Authorization: DPoP` and a proof, [`crate::hub_auth::HubCaller`]) is
//! taken only where the table says so, and refused everywhere else.
//!
//! The uploads and media routes and `PUT /v1/notes/objects/{sha256}` take
//! bounded request bodies (an upload or media part: 4 MiB) and check them
//! themselves ([`crate::uploads`],
//! [`crate::app::Host`]); every other route takes at most [`BODY_LIMIT`].

mod account;
mod agent_caller;
pub mod cloud_hub;
mod coordinator;
mod delegation;
pub mod devices;
mod fleet;
pub mod github;
mod health;
pub mod hub;
pub mod hub_gateway;
mod hub_grants;
mod hub_records;
mod launch;
mod media;
pub mod notes;
mod upload_parts;
mod uploads;

use crate::state::AppState;
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::routing::{get, post, put};
use axum::Router;
use std::time::Duration;
use tower_http::cors::CorsLayer;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

/// The largest request body accepted but by the uploads routes; the
/// largest they take is a device state (`devices::MAX_STATE_BYTES`).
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
    let small = Router::new()
        .route("/health", get(health::live))
        .route("/health/ready", get(health::ready))
        .route("/v1/sign-in", post(account::sign_in))
        .route("/v1/me", get(account::me))
        .merge(hub_routes())
        .merge(device_routes())
        .merge(github_routes())
        .route(
            "/v1/notes/libraries",
            get(notes::libraries).post(notes::create_library),
        )
        .route(
            "/v1/notes/libraries/{library_id}/changes",
            get(notes::changes),
        )
        .route(
            "/v1/notes/libraries/{library_id}/commit",
            post(notes::commit),
        )
        .route("/v1/notes/objects/missing", post(notes::missing))
        .layer(RequestBodyLimitLayer::new(BODY_LIMIT));
    let upload_routes = upload_routes()
        .merge(media_routes())
        .route(
            "/v1/notes/objects/{sha256}",
            put(notes::put_object).get(notes::get_object),
        )
        .route("/v1/hub/records/{op}", post(hub_records::op));
    let routes = small
        .merge(upload_routes)
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            options.request_timeout,
        ))
        .merge(image_routes());
    let routes = routes
        .with_state(state.clone())
        .merge(launch_routes(state))
        .layer(TraceLayer::new_for_http());
    match cors(&options.cors_origins) {
        Some(cors) => routes.layer(cors),
        None => routes,
    }
}

/// Single-request uploads and files sent in parts.
fn upload_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/uploads/{upload_id}/{name}",
            put(uploads::put).get(uploads::get).delete(uploads::delete),
        )
        .route(
            "/v1/uploads/{upload_id}/{name}/parts/{part}",
            put(upload_parts::put_part).get(upload_parts::get_part),
        )
        .route(
            "/v1/uploads/{upload_id}/{name}/manifest",
            put(upload_parts::complete).get(upload_parts::manifest),
        )
}

/// Generated media, as parts and a manifest (`media`).
fn media_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/media/{media_id}/{name}",
            put(media::complete)
                .get(media::manifest)
                .delete(media::delete),
        )
        .route(
            "/v1/media/{media_id}/{name}/parts/{part}",
            put(media::put_part).get(media::get_part),
        )
}

/// The device relay ([`devices`]).
fn device_routes() -> Router<AppState> {
    Router::new()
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
}

/// Aura's GitHub App ([`github`]).
fn github_routes() -> Router<AppState> {
    Router::new()
        .route("/v1/github/app", get(github::app))
        .route("/v1/github/connect", post(github::connect))
        .route("/v1/github/callback", get(github::browser::callback))
        .route("/v1/github/confirm", post(github::browser::confirm))
        .route(
            "/v1/github/connections",
            get(github::connections).delete(github::disconnect),
        )
        .route("/v1/github/token", post(github::token))
        .route("/v1/github/protect", post(github::protect))
}

/// Where the caller's hub is ([`hub`]).
fn hub_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/hub",
            get(hub::get).post(hub::register).delete(hub::retire),
        )
        .route("/v1/hub/heartbeat", post(hub::heartbeat))
        .route(
            "/v1/hub/cloud",
            get(cloud_hub::status)
                .post(cloud_hub::make)
                .delete(cloud_hub::destroy),
        )
        .route("/v1/hub/cloud/sleep", post(cloud_hub::sleep))
        .route("/v1/cloud/fleet", post(fleet::handle))
        .nest("/v1/cloud/fleet/runner", fleet::runner::routes())
        .route("/v1/hub/cloud/runner", post(fleet::managed::follow))
        .route("/v1/hub/cloud/coordinator", post(coordinator::reserve))
        .route("/v1/hub/grants", post(hub_grants::create))
        .route("/v1/hub/grants/orchestrate", post(hub_grants::orchestrate))
        .route(
            "/v1/hub/grants/{hub_id}",
            get(hub_grants::get).delete(hub_grants::revoke),
        )
        .route("/v1/hub/grants/{hub_id}/extend", post(hub_grants::extend))
        .route(hub_grants::TOKEN_PATH, post(hub_grants::token))
        .route("/v1/hub/gateway-token", post(hub_gateway::gateway_token))
        .route("/.well-known/jwks.json", get(hub_grants::jwks))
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

/// `/v1/cloud/launches`, with its own state: requests run phases for at
/// most 55 s (`aura_launch::phases`).
fn launch_routes(state: AppState) -> Router {
    launch::router(state)
        .layer(RequestBodyLimitLayer::new(BODY_LIMIT))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            std::time::Duration::from_secs(55),
        ))
}

fn image_routes() -> Router<AppState> {
    // Capture and first boot span several bounded provider operations.
    Router::new()
        .route("/v1/cloud/images", post(fleet::images::publish))
        .route(
            "/v1/cloud/recovery/grant",
            post(fleet::vms::recovery::grant),
        )
        .route("/v1/cloud/vms", post(fleet::vms::account_request))
        .layer(RequestBodyLimitLayer::new(BODY_LIMIT))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            std::time::Duration::from_secs(55),
        ))
}
