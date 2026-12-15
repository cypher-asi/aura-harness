//! The device relay's routes (see [`crate::devices`]).
//!
//! | Route | What |
//! |---|---|
//! | `GET /v1/devices` | Every published device state. |
//! | `PUT /v1/devices/{device_id}` | Publish this device's state (a JSON object). |
//! | `DELETE /v1/devices/{device_id}` | Forget the device and its waiting commands. |
//! | `GET /v1/devices/{device_id}/commands` | The commands waiting for it, by id. |
//! | `PUT /v1/devices/{device_id}/commands/{command_id}` | Leave a command (a JSON object); idempotent. |
//! | `DELETE /v1/devices/{device_id}/commands/{command_id}` | Take a command once applied. |
//!
//! All need a bearer token of a caller who has signed in
//! (`POST /v1/sign-in`); every answer is `Cache-Control: no-store`.

mod error;

pub use error::RelayError;

use crate::auth::Caller;
use crate::devices::{MAX_COMMAND_BYTES, MAX_PENDING_COMMANDS, MAX_STATE_BYTES};
use crate::error::ApiError;
use crate::state::AppState;
use aura_db::{Tenant, Uuid};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

/// Every published state: `{"devices":[{"device_id","state"}]}`.
pub(super) async fn list(
    State(state): State<AppState>,
    caller: Caller,
) -> Result<Response, RelayError> {
    let tenant = tenant(&state, &caller).await?;
    let devices: Vec<Value> = state
        .devices
        .states(tenant)
        .await?
        .into_iter()
        .filter_map(|(device, body)| {
            let state = stored(&body)?;
            Some(json!({ "device_id": device, "state": state }))
        })
        .collect();
    Ok(private(json!({ "devices": devices })))
}

/// Publish `device_id`'s state, replacing its last one.
pub(super) async fn publish(
    State(state): State<AppState>,
    caller: Caller,
    Path(device_id): Path<String>,
    body: Bytes,
) -> Result<StatusCode, RelayError> {
    let device = id(&device_id)?;
    let body = object(&body, MAX_STATE_BYTES)?;
    let tenant = tenant(&state, &caller).await?;
    state.devices.publish(tenant, device, body).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Forget `device_id`: its state and the commands waiting for it.
pub(super) async fn forget(
    State(state): State<AppState>,
    caller: Caller,
    Path(device_id): Path<String>,
) -> Result<StatusCode, RelayError> {
    let device = id(&device_id)?;
    let tenant = tenant(&state, &caller).await?;
    state.devices.forget(tenant, device).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The commands waiting for `device_id`:
/// `{"commands":[{"command_id","command"}]}`, by command id.
pub(super) async fn commands(
    State(state): State<AppState>,
    caller: Caller,
    Path(device_id): Path<String>,
) -> Result<Response, RelayError> {
    let device = id(&device_id)?;
    let tenant = tenant(&state, &caller).await?;
    let commands: Vec<Value> = state
        .devices
        .commands(tenant, device)
        .await?
        .into_iter()
        .filter_map(|(command, body)| {
            let body = stored(&body)?;
            Some(json!({ "command_id": command, "command": body }))
        })
        .collect();
    Ok(private(json!({ "commands": commands })))
}

/// Leave a command for `device_id`, which must have published a state.
/// Putting the same command id again replaces it, so a retry after a
/// lost answer never sends a command twice.
pub(super) async fn put_command(
    State(state): State<AppState>,
    caller: Caller,
    Path((device_id, command_id)): Path<(String, String)>,
    body: Bytes,
) -> Result<StatusCode, RelayError> {
    let (device, command) = (id(&device_id)?, id(&command_id)?);
    let body = object(&body, MAX_COMMAND_BYTES)?;
    let tenant = tenant(&state, &caller).await?;
    if !state.devices.known(tenant, device).await? {
        return Err(ApiError::NotFound("no such device: it has not published a state").into());
    }
    let waiting = state.devices.commands(tenant, device).await?;
    let again = waiting.iter().any(|(id, _)| *id == command);
    if !again && waiting.len() >= MAX_PENDING_COMMANDS {
        return Err(RelayError::TooManyCommands);
    }
    state
        .devices
        .put_command(tenant, device, command, body)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Take a command `device_id` applied; taking one already gone is fine.
pub(super) async fn take_command(
    State(state): State<AppState>,
    caller: Caller,
    Path((device_id, command_id)): Path<(String, String)>,
) -> Result<StatusCode, RelayError> {
    let (device, command) = (id(&device_id)?, id(&command_id)?);
    let tenant = tenant(&state, &caller).await?;
    state.devices.take_command(tenant, device, command).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The caller's tenant, or 404 before their first sign-in.
async fn tenant(state: &AppState, caller: &Caller) -> Result<Tenant, ApiError> {
    state
        .accounts
        .find(&caller.user)
        .await?
        .ok_or(ApiError::NotFound("no account yet: POST /v1/sign-in first"))
}

fn id(text: &str) -> Result<Uuid, RelayError> {
    Uuid::parse_str(text).map_err(|_| RelayError::Invalid("an id is not a UUID"))
}

/// `body` checked to be a JSON object of at most `limit` bytes, as it
/// will be stored.
fn object(body: &Bytes, limit: usize) -> Result<Vec<u8>, RelayError> {
    if body.len() > limit {
        return Err(RelayError::TooLarge { limit });
    }
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Object(_)) => Ok(body.to_vec()),
        _ => Err(RelayError::Invalid("the body is not a JSON object")),
    }
}

/// A stored body as JSON; one that isn't (written by hand, say) is left
/// out and logged.
fn stored(body: &[u8]) -> Option<Value> {
    match serde_json::from_slice(body) {
        Ok(value) => Some(value),
        Err(error) => {
            tracing::warn!(%error, "a stored relay body is not JSON; left out");
            None
        }
    }
}

/// A per-user answer, which no cache may keep.
fn private(body: Value) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}
