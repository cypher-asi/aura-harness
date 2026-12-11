//! Where the caller's hub is (see [`crate::hubs`]).
//!
//! | Route | What |
//! |---|---|
//! | `GET /v1/hub` | The caller's hub, or 404. A retired one is 404 too. |
//! | `POST /v1/hub` | Register or replace it; 409 `HUB_TAKEN` while another live hub holds it, 401 `FRESH_SIGN_IN_REQUIRED` when a live hub would change on a sign-in over 10 minutes old. |
//! | `POST /v1/hub/heartbeat` | The hub says it is up: `{"hub_id","wire_version","state"}`, with its hub token (`hub:self`) or from the session that registered it. |
//! | `DELETE /v1/hub` | Retire it; a live hub needs a fresh sign-in (401 `FRESH_SIGN_IN_REQUIRED`). |
//!
//! The `session_id` kept is the caller's token's, never the body's
//! (`crate::hubs::decide`).
//!
//! Each takes a zID bearer token and makes the caller's account on first
//! use, as `POST /v1/sign-in` does; every answer is `Cache-Control:
//! no-store`.

use crate::auth::Caller;
use crate::error::ApiError;
use crate::hub_auth::{scopes, HubAuthError, Principal};
use crate::hubs::{decide, is_live, HubRecord, HubState, Refusal, Registrant, Registration};
use crate::state::AppState;
use aura_db::{Tenant, Uuid};
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

/// Largest registration body.
const MAX_BODY: usize = 16 * 1024;

/// A hub request that could not be served.
#[derive(Debug, thiserror::Error)]
pub enum HubError {
    /// Sign-in or the database: as everywhere else.
    #[error(transparent)]
    Api(#[from] ApiError),
    /// The body isn't a registration, or names a hub that isn't this one.
    #[error("{0}")]
    Invalid(String),
    /// Another live hub holds the account.
    #[error("{0}")]
    Taken(String),
    /// A live hub changes only with a sign-in under 10 minutes old.
    #[error("{0}")]
    NotFresh(String),
}

impl From<aura_db::DbError> for HubError {
    fn from(error: aura_db::DbError) -> Self {
        Self::Api(error.into())
    }
}

impl From<HubAuthError> for HubError {
    fn from(error: HubAuthError) -> Self {
        Self::Api(error.into())
    }
}

impl From<Refusal> for HubError {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Invalid(why) => Self::Invalid(why.to_string()),
            Refusal::Taken => Self::Taken(refusal.to_string()),
            Refusal::NotFresh => Self::NotFresh(refusal.to_string()),
        }
    }
}

impl IntoResponse for HubError {
    fn into_response(self) -> Response {
        let message = self.to_string();
        let (status, code) = match self {
            Self::Api(error) => return error.into_response(),
            Self::Invalid(_) => (StatusCode::BAD_REQUEST, "INVALID_REQUEST"),
            Self::Taken(_) => (StatusCode::CONFLICT, "HUB_TAKEN"),
            Self::NotFresh(_) => (StatusCode::UNAUTHORIZED, "FRESH_SIGN_IN_REQUIRED"),
        };
        let body = json!({ "error": { "code": code, "message": message } });
        (status, Json(body)).into_response()
    }
}

/// The caller's hub: `{"hub": {...}}`, or 404.
pub(super) async fn get(
    State(state): State<AppState>,
    caller: Caller,
) -> Result<Response, HubError> {
    let tenant = tenant(&state, &caller).await?;
    let hub = live(&state, tenant)
        .await?
        .ok_or(ApiError::NotFound("no hub yet"))?;
    Ok(private(&hub))
}

/// Register or replace the caller's hub with the body's registration.
pub(super) async fn register(
    State(state): State<AppState>,
    caller: Caller,
    body: Bytes,
) -> Result<Response, HubError> {
    if body.len() > MAX_BODY {
        return Err(HubError::Invalid(format!(
            "the body is over {MAX_BODY} bytes"
        )));
    }
    let registration: Registration =
        serde_json::from_slice(&body).map_err(|e| HubError::Invalid(format!("the body: {e}")))?;
    let tenant = tenant(&state, &caller).await?;
    let current = state.hubs.get(tenant).await?;
    let registrant = Registrant {
        session_id: caller.session_id.as_deref(),
        fresh: caller.is_fresh(),
    };
    let hub = decide(current.as_ref(), registration, registrant, now_ms())?;
    state.hubs.put(tenant, &hub).await?;
    Ok(private(&hub))
}

/// What a heartbeat says.
#[derive(Deserialize)]
struct Heartbeat {
    hub_id: Uuid,
    #[serde(default)]
    wire_version: Option<u32>,
    /// `active`, for an activating hub that now serves.
    #[serde(default)]
    state: Option<HubState>,
}

/// The hub says it is up; 404 when the caller has no hub, 400 when it
/// isn't this one. A hub beats with its hub token (scope `hub:self`, its
/// own `hub_id` only); a device with a zID token of the session that
/// registered the hub.
pub(super) async fn heartbeat(
    State(state): State<AppState>,
    principal: Principal,
    body: Bytes,
) -> Result<StatusCode, HubError> {
    let beat: Heartbeat =
        serde_json::from_slice(&body).map_err(|e| HubError::Invalid(format!("the body: {e}")))?;
    let tenant = match &principal {
        Principal::User(caller) => tenant(&state, caller).await?,
        Principal::Hub(hub) => {
            hub.require(scopes::SELF)?;
            if hub.hub_id != beat.hub_id {
                return Err(HubError::Invalid("a hub beats only for itself".to_string()));
            }
            hub.tenant
        }
    };
    let mut hub = live(&state, tenant)
        .await?
        .ok_or(ApiError::NotFound("no hub yet"))?;
    if hub.hub_id != beat.hub_id {
        return Err(HubError::Invalid("that hub was replaced".to_string()));
    }
    if let Principal::User(caller) = &principal {
        if hub.registration.session_id.is_some() && hub.registration.session_id != caller.session_id
        {
            return Err(HubError::Taken(
                "only the session that registered the hub beats for it".to_string(),
            ));
        }
    }
    hub.last_seen_at_ms = now_ms();
    if let Some(version) = beat.wire_version {
        hub.registration.wire_version = version;
    }
    if let Some(next) = beat.state {
        hub.registration.state = next_state(hub.registration.state, next)?;
    }
    state.hubs.put(tenant, &hub).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The state a heartbeat may move a hub to: only from activating (or
/// active) to active.
fn next_state(now: HubState, next: HubState) -> Result<HubState, HubError> {
    match (now, next) {
        (HubState::Activating | HubState::Active, HubState::Active) => Ok(HubState::Active),
        _ => Err(HubError::Invalid(
            "a heartbeat only moves an activating hub to active".to_string(),
        )),
    }
}

/// Retire the caller's hub; retiring none is fine. A live hub needs a
/// fresh sign-in, so a token taken from a device long ago can't retire it
/// to register another in its place.
pub(super) async fn retire(
    State(state): State<AppState>,
    caller: Caller,
) -> Result<StatusCode, HubError> {
    let tenant = tenant(&state, &caller).await?;
    if let Some(mut hub) = state.hubs.get(tenant).await? {
        if is_live(&hub, now_ms()) && !caller.is_fresh() {
            return Err(Refusal::NotFresh.into());
        }
        hub.registration.state = HubState::Retired;
        state.hubs.put(tenant, &hub).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// The tenant's hub unless it is retired.
async fn live(state: &AppState, tenant: Tenant) -> Result<Option<HubRecord>, HubError> {
    Ok(state
        .hubs
        .get(tenant)
        .await?
        .filter(|hub| hub.registration.state != HubState::Retired))
}

async fn tenant(state: &AppState, caller: &Caller) -> Result<Tenant, ApiError> {
    Ok(state.accounts.sign_in(&caller.user).await?)
}

/// Now, in ms since the Unix epoch.
pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

fn private(hub: &HubRecord) -> Response {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({ "hub": hub })),
    )
        .into_response()
}
