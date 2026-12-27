//! The caller's cloud hub, made by aura-api in the boxd account its
//! `BOXD_API_KEY` belongs to (see [`crate::cloud_hubs`]).
//!
//! | Route | What |
//! |---|---|
//! | `POST /v1/hub/cloud` | Body `{}`: the hub is made from the release CI published, never one a device names. Make it, wake it, or carry on, for up to about 18 s: `{"cloud_hub": {state, step, step_text, machine, hub_id, reason, asleep, ..}}`. A made hub keeps its release; `reason` says when a newer one is published. Poll until `state` is `ready` or `failed`. Needs a sign-in under 10 minutes old. |
//! | `GET /v1/hub/cloud` | Where it stands, running no step; 404 when never asked for. |
//! | `POST /v1/hub/cloud/sleep` | Hibernate the made hub until the next make; one being made is left as it is. 404 when never asked for. Needs a fresh sign-in. |
//! | `DELETE /v1/hub/cloud` | Destroy it: machine, grant and `hubs` row (204). Needs a fresh sign-in. |
//!
//! Errors: 503 `CLOUD_HUBS_UNAVAILABLE` without `BOXD_API_KEY`, 401
//! `FRESH_SIGN_IN_REQUIRED`, 400 `HUB_BUILD_REQUIRED` for nonempty input,
//! 503 `HUB_RELEASE_UNAVAILABLE` while CI has published no release boxd
//! can restore, 409 `CLOUD_ORG_SHARED` while another user's hub runs
//! there (none of these make or count anything), 429 `TOO_MANY_HUBS`, 502/503
//! `CLOUD_HUB_BOXD` when boxd fails, 502 `CLOUD_HUB_CLEANUP` when a
//! destroy left something behind. Every answer is `Cache-Control:
//! no-store`.

use crate::auth::Caller;
use crate::cloud_hubs::{CloudHubs, MakeError, Owner};
use crate::error::ApiError;
use crate::state::AppState;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::sync::Arc;

/// Public managed runner refusal stages. Never include request or upstream data.
#[derive(Clone, Copy, Debug)]
pub enum RunnerReason {
    Request,
    Session,
    GithubConfig,
    Account,
    GithubLink,
    Enrollment,
    PoolMissing,
    GrantMissing,
    GrantConflict,
    ChannelDisabled,
    ReceiptInvalid,
    CaptureMismatch,
    SnapshotCheck,
    SnapshotNotReady,
    BoxdPermission,
    RosterInvalid,
    RosterMissing,

    Binding,
    Capacity,
    Release,
    GithubAccess,
    Allocation,
    PartialAllocation,
    Instance,
    Receipt,
    Startup,
    Dispatch,
    NodeTransport,
    NodeAccess,
    NodeConflict,
    StageOccupied,
    StageJournal,
    StageDestination,
    NodeLimit,
    NodeFailure,
    Lease,
    Rotation,
}

impl RunnerReason {
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::Request => "request",
            Self::Session => "session",
            Self::GithubConfig => "github_config",
            Self::Account => "account",
            Self::GithubLink => "github_link",
            Self::PoolMissing => "pool_missing",
            Self::GrantMissing => "grant_missing",
            Self::GrantConflict => "grant_conflict",
            Self::ChannelDisabled => "channel_disabled",
            Self::ReceiptInvalid => "release_receipt",
            Self::CaptureMismatch => "capture_mismatch",
            Self::SnapshotCheck => "snapshot_check",
            Self::SnapshotNotReady => "snapshot_not_ready",
            Self::BoxdPermission => "boxd_permission",
            Self::RosterInvalid => "roster_invalid",
            Self::RosterMissing => "roster_missing",
            Self::Enrollment => "enrollment",
            Self::Binding => "binding",
            Self::Capacity => "capacity",
            Self::Release => "release",
            Self::GithubAccess => "github_access",
            Self::Allocation => "allocation",
            Self::PartialAllocation => "partial_allocation",
            Self::Instance => "instance",
            Self::Receipt => "receipt",
            Self::Startup => "startup",
            Self::NodeTransport => "node_transport",
            Self::NodeAccess => "node_access",
            Self::NodeConflict => "node_conflict",
            Self::StageOccupied => "stage_occupied",
            Self::StageJournal => "stage_journal",
            Self::StageDestination => "stage_destination",
            Self::NodeLimit => "node_limit",
            Self::NodeFailure => "node_failure",
            Self::Dispatch => "dispatch",
            Self::Lease => "lease",
            Self::Rotation => "rotation",
        }
    }

    /// Add context only to generic fleet refusals from shared helpers.
    pub(super) fn classify(self, error: CloudHubError) -> CloudHubError {
        match error {
            CloudHubError::Fleet => CloudHubError::Managed(self),
            other => other,
        }
    }
}

/// A cloud hub request that could not be served.
#[derive(Debug, thiserror::Error)]
pub enum CloudHubError {
    /// No matching authorized slot.
    #[error("Cloud machine unavailable or access denied.")]
    Fleet,
    /// A managed runner refused at a known stage.
    #[error("Managed runner refused.")]
    Managed(RunnerReason),
    /// Invalid or conflicting coordinator slot request.
    #[error("coordinator slot refused")]
    SlotRefused,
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
    /// CI has published no cloud release boxd can restore.
    #[error("No published cloud release is available yet.")]
    NoRelease,
    /// The device attempted to supply build data.
    #[error("{0}")]
    NoBuild(String),
    /// Another user's hub runs in the org; nothing was made.
    #[error("{0}")]
    OrgShared(String),
    /// boxd failed; `true` when another try later may work.
    #[error("{0}")]
    Boxd(String, bool),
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
            MakeError::OrgShared(_) => Self::OrgShared(format!("{error}; nothing was made")),
            MakeError::Boxd { why, transient } => Self::Boxd(why, transient),
            MakeError::Cleanup(left) => Self::Cleanup(format!(
                "the cloud hub was only partly destroyed; try again: {left}"
            )),
        }
    }
}

impl IntoResponse for CloudHubError {
    fn into_response(self) -> Response {
        self.response(None)
    }
}

impl CloudHubError {
    pub(super) fn response(self, request_id: Option<&str>) -> Response {
        let message = self.to_string();
        let (status, code) = match self {
            Self::Managed(reason) => {
                return (
                    StatusCode::FORBIDDEN,
                    private(&json!({"error":{"code":"FLEET_REFUSED","reason":reason.code()}})),
                )
                    .into_response()
            }
            Self::Fleet => (StatusCode::FORBIDDEN, "FLEET_REFUSED"),
            Self::SlotRefused => (StatusCode::CONFLICT, "COORDINATOR_REFUSED"),
            Self::Api(error) => return error.into_response(),
            Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "CLOUD_HUBS_UNAVAILABLE"),
            Self::NotFresh => (StatusCode::UNAUTHORIZED, "FRESH_SIGN_IN_REQUIRED"),
            Self::TooMany(_) => (StatusCode::TOO_MANY_REQUESTS, "TOO_MANY_HUBS"),
            Self::Cleanup(_) => (StatusCode::BAD_GATEWAY, "CLOUD_HUB_CLEANUP"),
            Self::NoRelease => (StatusCode::SERVICE_UNAVAILABLE, "HUB_RELEASE_UNAVAILABLE"),
            Self::NoBuild(_) => (StatusCode::BAD_REQUEST, "HUB_BUILD_REQUIRED"),
            Self::OrgShared(_) => (StatusCode::CONFLICT, "CLOUD_ORG_SHARED"),
            Self::Boxd(_, true) => (StatusCode::SERVICE_UNAVAILABLE, "CLOUD_HUB_BOXD"),
            Self::Boxd(_, false) => (StatusCode::BAD_GATEWAY, "CLOUD_HUB_BOXD"),
        };
        let mut body = json!({ "error": { "code": code, "message": message } });
        if let Some(id) = request_id {
            body["error"]["request_id"] = json!(id);
        }
        (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
    }
}

/// Make the caller's cloud hub from the published release, or carry on.
pub(super) async fn make(
    State(state): State<AppState>,
    caller: Caller,
    body: Bytes,
) -> Result<Response, CloudHubError> {
    let hubs = configured(&state)?;
    if !caller.is_fresh() {
        return Err(CloudHubError::NotFresh);
    }
    empty_request(&body)?;
    let release = super::fleet::images::published(&state, hubs).await?;
    let tenant = state.accounts.sign_in(&caller.user).await?;
    let owner = owner(&state, &caller, tenant);
    let making = hubs.make(&owner, &release).await?;
    Ok(private(&json!({ "cloud_hub": making.view() })))
}

/// Put the caller's made cloud hub to sleep.
pub(super) async fn sleep(
    State(state): State<AppState>,
    caller: Caller,
) -> Result<Response, CloudHubError> {
    let hubs = configured(&state)?;
    if !caller.is_fresh() {
        return Err(CloudHubError::NotFresh);
    }
    let tenant = state.accounts.sign_in(&caller.user).await?;
    let making = hubs
        .sleep(&owner(&state, &caller, tenant))
        .await?
        .ok_or(ApiError::NotFound("no cloud hub was asked for"))?;
    Ok(private(&json!({ "cloud_hub": making.view() })))
}

/// A device may request activation, never designate code, credentials or a VM.
fn empty_request(body: &[u8]) -> Result<(), CloudHubError> {
    if matches!(serde_json::from_slice::<Value>(body), Ok(Value::Object(fields)) if fields.is_empty())
    {
        return Ok(());
    }
    Err(CloudHubError::NoBuild(
        "Update Aura: only the server selects the cloud build. Send an empty object.".into(),
    ))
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

pub(super) fn configured(state: &AppState) -> Result<&Arc<CloudHubs>, CloudHubError> {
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

pub(super) fn private(body: &Value) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Json(body.clone())).into_response()
}
