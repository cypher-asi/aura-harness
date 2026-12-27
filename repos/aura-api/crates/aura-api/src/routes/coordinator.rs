//! One private reservation per owner, not a general boxd proxy. A lost
//! reply can be retried: the provider name is fixed, and even on reuse
//! we check the current grant, hub, org and exact binding. No node boot,
//! writer handoff or machine credentials are part of this receipt.

use super::cloud_hub::{configured, private, CloudHubError as Error};
use crate::cloud_hubs::boxd::{LABEL_ROLE, LABEL_USER};
use crate::cloud_hubs::{CloudHubs, NewHubVm};
use crate::error::ApiError;
use crate::hub_auth::{scopes, HubCaller};
use crate::state::AppState;
use axum::{body::Bytes, extract::State, response::Response};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    agent_id: String,
}

pub(super) async fn reserve(
    State(state): State<AppState>,
    caller: HubCaller,
    body: Bytes,
) -> Result<Response, Error> {
    caller
        .require(scopes::COORDINATOR)
        .map_err(ApiError::from)?;
    let hubs = configured(&state)?;
    if !hubs.coordinator_slots {
        return Err(Error::Unavailable);
    }
    let Request { agent_id } = serde_json::from_slice(&body).map_err(|_| Error::SlotRefused)?;
    if agent_id.len() != 64
        || !agent_id
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(Error::SlotRefused);
    }
    super::delegation::authorize(&state, hubs, &caller, scopes::COORDINATOR).await?;
    let machine = slot(hubs, &caller, agent_id).await?;
    Ok(private(&json!({"machine":machine})))
}

async fn slot(hubs: &CloudHubs, caller: &HubCaller, agent_id: String) -> Result<String, Error> {
    let user = caller.tenant.user_id;
    let request = NewHubVm {
        name: format!("aura-coord-{}", user.simple()),
        size: "2x8".into(),
        labels: [
            (LABEL_ROLE.into(), "coordinator".into()),
            (LABEL_USER.into(), user.to_string()),
            ("aura.hub".into(), caller.hub_id.to_string()),
            ("aura.agent".into(), agent_id),
        ]
        .into(),
    };
    let vm = match hubs
        .boxd
        .get(&request.name)
        .await
        .map_err(|_| Error::SlotRefused)?
    {
        Some(existing) => existing,
        None => hubs
            .boxd
            .create(&request)
            .await
            .map_err(|_| Error::SlotRefused)?,
    };
    if vm.name != request.name || vm.shared || !vm.isolated || vm.labels != request.labels {
        return Err(Error::SlotRefused);
    }
    Ok(request.name)
}
