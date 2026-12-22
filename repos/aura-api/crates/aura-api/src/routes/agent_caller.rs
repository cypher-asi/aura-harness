//! Authentication only for launches and account agent VMs. The marker
//! selects hub auth; neither a bad marker nor a failed proof falls back.
use super::cloud_hub::{configured, CloudHubError as Error};
use super::coordinator;
use crate::auth::{Caller, ZosUserId};
use crate::error::ApiError;
use crate::hub_auth::{scopes, HubAuthError, HubCaller};
use crate::state::AppState;
use aura_db::Tenant;
use axum::extract::FromRequestParts;
use axum::http::{header, request::Parts};

pub(super) struct AgentCaller {
    pub user: ZosUserId,
    pub fresh: bool,
    bound: Option<Tenant>,
}

impl From<Caller> for AgentCaller {
    fn from(device: Caller) -> Self {
        Self {
            fresh: device.is_fresh(),
            user: device.user,
            bound: None,
        }
    }
}

impl AgentCaller {
    pub fn delegated(&self) -> bool {
        self.bound.is_some()
    }

    pub async fn tenant(&self, state: &AppState) -> Result<Option<Tenant>, aura_db::DbError> {
        Ok(state.accounts.find(&self.user).await?.filter(|tenant| {
            self.bound
                .is_none_or(|t| t.org_id == tenant.org_id && t.user_id == tenant.user_id)
        }))
    }
}

impl FromRequestParts<AppState> for AgentCaller {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Error> {
        let mut markers = parts.headers.get_all("x-aura-cloud-hub").iter();
        let Some(marker) = markers.next() else {
            return Ok(Caller::from_request_parts(parts, state).await?.into());
        };
        if marker != "1"
            || markers.next().is_some()
            || parts.headers.get_all(header::AUTHORIZATION).iter().count() != 1
            || parts.headers.get_all("dpop").iter().count() != 1
        {
            return Err(ApiError::from(HubAuthError::Refused).into());
        }
        let hub = HubCaller::from_request_parts(parts, state).await?;
        coordinator::authorize(state, configured(state)?, &hub, scopes::AGENT_LAUNCH).await?;
        // Live delegation replaces interactive freshness, not spend authority.
        Ok(Self {
            user: hub.user,
            fresh: true,
            bound: Some(hub.tenant),
        })
    }
}
