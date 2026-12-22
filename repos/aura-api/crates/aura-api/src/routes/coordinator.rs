//! One private reservation per owner, not a general boxd proxy. A lost
//! reply can be retried: the provider name is fixed, and even on reuse
//! we check the current grant, hub, org and exact binding. No node boot,
//! writer handoff or machine credentials are part of this receipt.

use super::cloud_hub::{configured, private, CloudHubError as Error};
use crate::cloud_hubs::boxd::{LABEL_ROLE, LABEL_USER, ROLE_HUB};
use crate::cloud_hubs::{machine_name, CloudHubs, MakeState, NewHubVm, VmStatus};
use crate::error::ApiError;
use crate::hub_auth::{scopes, HubAuthError, HubCaller};
use crate::hubs::{HubKind, HubState};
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
    authorize(&state, hubs, &caller, scopes::COORDINATOR).await?;
    let machine = slot(hubs, &caller, agent_id).await?;
    Ok(private(&json!({"machine":machine})))
}

// Recheck the requested scope on both the token and the current grant,
// bypassing the short liveness cache for every billable operation.
pub(super) async fn authorize(
    state: &AppState,
    hubs: &CloudHubs,
    caller: &HubCaller,
    scope: &'static str,
) -> Result<(), Error> {
    caller.require(scope).map_err(ApiError::from)?;
    let tenant = caller.tenant;
    let name = machine_name(tenant.user_id);
    let grant = state.grants.get(tenant, caller.hub_id).await?;
    let current = state.hubs.get(tenant).await?;
    let making = hubs.makings.get(tenant).await?;
    if !grant.is_some_and(|g| {
        g.is_live(super::hub::now_ms())
            && g.user == caller.claims.sub
            && g.jkt == caller.claims.cnf.jkt
            && g.hub_id == caller.hub_id
            && g.scopes.iter().any(|s| s == scope)
    }) || !current.is_some_and(|h| {
        h.hub_id == caller.hub_id
            && h.registration.kind == HubKind::Cloud
            && h.registration.state == HubState::Active
            && h.registration.machine.as_ref() == Some(&name)
    }) || !making.is_some_and(|m| {
        m.hub_id == Some(caller.hub_id)
            && m.state == MakeState::Ready
            && !m.asleep
            && m.machine == name
    }) {
        return Err(ApiError::from(HubAuthError::NotLive).into());
    }
    let user = tenant.user_id.to_string();
    let visible = hubs
        .boxd
        .list(&[(LABEL_ROLE, ROLE_HUB)])
        .await
        .map_err(|_| Error::SlotRefused)?;
    if visible.iter().any(|vm| !vm.has_label(LABEL_USER, &user)) {
        return Err(Error::OrgShared("a separate cloud org is required".into()));
    }
    if !visible.iter().any(|vm| {
        vm.name == name
            && vm.has_label(LABEL_ROLE, ROLE_HUB)
            && vm.isolated
            && !vm.shared
            && vm.status == VmStatus::Running
    }) {
        return Err(Error::SlotRefused);
    }
    Ok(())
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
