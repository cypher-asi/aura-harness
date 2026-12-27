//! Live authorization shared by coordinator reservations, agent launches and runner access.
use super::cloud_hub::CloudHubError as Error;
use crate::cloud_hubs::boxd::{LABEL_ROLE, LABEL_USER, ROLE_HUB};
use crate::cloud_hubs::{machine_name, CloudHubs, MakeState, VmStatus};
use crate::error::ApiError;
use crate::hub_auth::{HubAuthError, HubCaller};
use crate::hubs::{HubKind, HubState};
use crate::state::AppState;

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
