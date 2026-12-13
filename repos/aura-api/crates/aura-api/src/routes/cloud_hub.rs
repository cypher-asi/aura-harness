//! The caller's cloud hub, made by aura-api in Aura's central boxd
//! account (see [`crate::cloud_hubs`]).
//!
//! | Route | What |
//! |---|---|
//! | `POST /v1/hub/cloud` | Make it, or carry on making it, for up to about 18 s: `{"cloud_hub": {state, step, step_text, machine, hub_id, reason, ..}}`. Poll until `state` is `ready` or `failed`. Needs a sign-in under 10 minutes old. |
//! | `GET /v1/hub/cloud` | Where it stands, running no step; 404 when never asked for. |
//! | `DELETE /v1/hub/cloud` | Destroy it: machine, keys, grant and `hubs` row (204). Needs a fresh sign-in. |
//!
//! Errors: 503 `CLOUD_HUBS_UNAVAILABLE` without `BOXD_API_KEY`, 401
//! `FRESH_SIGN_IN_REQUIRED`, 429 `TOO_MANY_HUBS`, 503
//! `HUB_BUILD_UNAVAILABLE` when the hub build isn't published (nothing is
//! made or counted), 502
//! `CLOUD_HUB_CLEANUP` when a destroy left something behind. Every
//! answer is `Cache-Control: no-store`.

use crate::auth::Caller;
use crate::cloud_hubs::{CloudHubs, MakeError, Owner};
use crate::error::ApiError;
use crate::state::AppState;
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::sync::Arc;

/// A cloud hub request that could not be served.
#[derive(Debug, thiserror::Error)]
pub enum CloudHubError {
    /// Sign-in or the database: as everywhere else.
    #[error(transparent)]
    Api(#[from] ApiError),
    /// No central boxd key is configured.
    #[error("cloud hubs aren't set up on this server (no BOXD_API_KEY)")]
    Unavailable,
    /// Making or destroying a hub needs a recent sign-in.
    #[error(
        "sign in again: making or destroying a cloud hub needs a sign-in under 10 minutes old"
    )]
    NotFresh,
    /// The day's attempts are used up.
    #[error("{0}")]
    TooMany(String),
    /// A destroy left something behind.
    #[error("{0}")]
    Cleanup(String),
    /// The hub build isn't published; nothing was made.
    #[error("{0}")]
    NoBuild(String),
}

impl From<aura_db::DbError> for CloudHubError {
    fn from(error: aura_db::DbError) -> Self {
        Self::Api(error.into())
    }
}

impl From<MakeError> for CloudHubError {
    fn from(error: MakeError) -> Self {
        match error {
            MakeError::Db(error) => error.into(),
            MakeError::TooMany => Self::TooMany(error.to_string()),
            MakeError::NoBuild(_) => {
                Self::NoBuild(format!("{error}; nothing was made, try again later"))
            }
            MakeError::Cleanup(left) => Self::Cleanup(format!(
                "the cloud hub was only partly destroyed; try again: {left}"
            )),
        }
    }
}

impl IntoResponse for CloudHubError {
    fn into_response(self) -> Response {
        let message = self.to_string();
        let (status, code) = match self {
            Self::Api(error) => return error.into_response(),
            Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "CLOUD_HUBS_UNAVAILABLE"),
            Self::NotFresh => (StatusCode::UNAUTHORIZED, "FRESH_SIGN_IN_REQUIRED"),
            Self::TooMany(_) => (StatusCode::TOO_MANY_REQUESTS, "TOO_MANY_HUBS"),
            Self::Cleanup(_) => (StatusCode::BAD_GATEWAY, "CLOUD_HUB_CLEANUP"),
            Self::NoBuild(_) => (StatusCode::SERVICE_UNAVAILABLE, "HUB_BUILD_UNAVAILABLE"),
        };
        let body = json!({ "error": { "code": code, "message": message } });
        (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
    }
}

/// Make the caller's cloud hub, or carry on making it.
pub(super) async fn make(
    State(state): State<AppState>,
    caller: Caller,
) -> Result<Response, CloudHubError> {
    let hubs = configured(&state)?;
    if !caller.is_fresh() {
        return Err(CloudHubError::NotFresh);
    }
    let tenant = state.accounts.sign_in(&caller.user).await?;
    let owner = owner(&state, &caller, tenant);
    let making = hubs.make(&owner).await?;
    Ok(private(&json!({ "cloud_hub": making.view() })))
}

/// Where making the caller's cloud hub stands.
pub(super) async fn status(
    State(state): State<AppState>,
    caller: Caller,
) -> Result<Response, CloudHubError> {
    let hubs = configured(&state)?;
    let tenant = state.accounts.sign_in(&caller.user).await?;
    let making = hubs
        .status(tenant)
        .await?
        .ok_or(ApiError::NotFound("no cloud hub was asked for"))?;
    Ok(private(&json!({ "cloud_hub": making.view() })))
}

/// Destroy the caller's cloud hub.
pub(super) async fn destroy(
    State(state): State<AppState>,
    caller: Caller,
) -> Result<StatusCode, CloudHubError> {
    let hubs = configured(&state)?;
    if !caller.is_fresh() {
        return Err(CloudHubError::NotFresh);
    }
    let tenant = state.accounts.sign_in(&caller.user).await?;
    hubs.destroy(&owner(&state, &caller, tenant)).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn configured(state: &AppState) -> Result<&Arc<CloudHubs>, CloudHubError> {
    state.cloud_hubs.as_ref().ok_or(CloudHubError::Unavailable)
}

fn owner<'a>(state: &'a AppState, caller: &'a Caller, tenant: aura_db::Tenant) -> Owner<'a> {
    Owner {
        tenant,
        caller,
        hubs: state.hubs.as_ref(),
        grants: state.grants.as_ref(),
        hub_auth: state.hub_auth.as_ref(),
    }
}

fn private(body: &Value) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Json(body.clone())).into_response()
}
