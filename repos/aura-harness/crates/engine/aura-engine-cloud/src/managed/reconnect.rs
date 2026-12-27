//! Only the production fleet may attest an incumbent and relay its queue.
//! Neither the response nor the machine domain selects a network destination.
//! The relay must enforce the attested instance and lease epoch on every call.
use super::{ManagedProvider, Slot, Status};
use crate::hub::node_client::NodeClient;
use crate::provider::MachineInfo;
use crate::queue_runner::runner_name;
use crate::{CloudError, CloudResult};
use aura_config::BoxdToken;
use aura_exec_merge_queue::lease::LeaseRecord;
use aura_exec_merge_queue::runner::RunnerApi;
use chrono::{DateTime, Utc};
use serde::Deserialize;

const OP: &str = "managed runner reconnect";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    scope: String,
    identity_id: String,
    instance_id: String,
    tenant_user_id: String,
    machine: Slot,
    repository: String,
    repository_id: u64,
    target: String,
    lease: LeaseRecord,
    expires_at: DateTime<Utc>,
    token: String,
}

#[derive(Clone, Debug)]
pub(crate) struct Fence {
    lease: LeaseRecord,
    expires_at: DateTime<Utc>,
    identity_id: String,
}

impl Fence {
    pub(crate) fn matches(&self, provider: &ManagedProvider, lease: Option<&LeaseRecord>) -> bool {
        let now = Utc::now();
        lease == Some(&self.lease)
            && self.lease.expires_at > now
            && self.expires_at > now
            && provider.identity_matches(&self.identity_id)
    }
}

pub(crate) fn refused() -> CloudError {
    CloudError::InvalidResponse {
        op: OP,
        message: "could not verify an existing managed runner and its live lease; turnover held"
            .into(),
    }
}

impl ManagedProvider {
    fn identity_matches(&self, id: &str) -> bool {
        !id.trim().is_empty()
            && self
                .auth
                .identity()
                .zid_account()
                .is_some_and(|account| account.identity_id == id)
    }

    async fn grant(&self, repo: &str, id: u64, target: &str) -> CloudResult<Grant> {
        let token = self
            .auth
            .zid_access_token(330)
            .await
            .map_err(|_| refused())?
            .filter(|token| !token.trim().is_empty())
            .ok_or_else(refused)?;
        let mut response = self
            .client
            .post(format!("{}/runner/reconnect", self.endpoint))
            .bearer_auth(token.as_str())
            .json(&serde_json::json!({
                "name": runner_name(repo), "repository": repo, "repository_id": id, "target": target
            }))
            .send()
            .await
            .map_err(|err| self.request_error(OP, &err))?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(self.refusal("reconnect", response, Some(refused())).await);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| refused())? {
            if bytes.len() + chunk.len() > 65536 {
                return Err(refused());
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| refused())
    }

    pub(crate) async fn incumbent(
        &self,
        repo: &str,
        id: u64,
        target: &str,
    ) -> CloudResult<(MachineInfo, NodeClient, Fence)> {
        if id == 0 || target.trim().is_empty() {
            return Err(refused());
        }
        let grant = self.grant(repo, id, target).await?;
        grant.validate(self, repo, id, target)?;
        let mut machine = MachineInfo::from(grant.machine);
        machine.id = grant.instance_id;
        let client = NodeClient::relay(
            machine.name.clone(),
            format!("{}/runner", self.endpoint),
            BoxdToken::new(grant.token),
            self.client.clone(),
        );
        let page = client.page(0).await.map_err(|_| refused())?;
        if page.owner != grant.lease.owner || page.repository_id != Some(id) || page.drained {
            return Err(refused());
        }
        let fence = Fence {
            lease: grant.lease,
            expires_at: grant.expires_at,
            identity_id: grant.identity_id,
        };
        if !fence.matches(self, Some(&fence.lease)) {
            return Err(refused());
        }
        Ok((machine, client, fence))
    }
}

impl Grant {
    fn validate(
        &self,
        provider: &ManagedProvider,
        repo: &str,
        id: u64,
        target: &str,
    ) -> CloudResult<()> {
        if self.scope != "queue-incumbent-v1"
            || !provider.identity_matches(&self.identity_id)
            || self.machine.name != runner_name(repo)
            || !matches!(self.machine.status, Status::Running)
            || self.instance_id.trim().is_empty()
            || self.tenant_user_id.trim().is_empty()
            || self.machine.labels.get("aura.user") != Some(&self.tenant_user_id)
            || self
                .machine
                .labels
                .get(crate::names::LABEL_ROLE)
                .map(String::as_str)
                != Some(crate::queue_runner::ROLE_QUEUE_RUNNER)
            || self.machine.labels.get("aura.managed").map(String::as_str) != Some("fleet-v1")
            || self.repository != repo
            || self.repository_id != id
            || self.target != target
            || self.lease.owner != format!("runner:{}", self.machine.name)
            || self.lease.epoch == 0
            || self.lease.expires_at <= Utc::now()
            || self.expires_at <= Utc::now()
            || self.token.trim().is_empty()
        {
            return Err(refused());
        }
        Ok(())
    }
}
