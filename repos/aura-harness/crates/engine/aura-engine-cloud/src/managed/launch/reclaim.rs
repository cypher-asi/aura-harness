//! Claiming a launched machine's node again through the API
//! (`POST /v1/cloud/launches/claim`).
//!
//! A managed slot gives the hub no shell, so the hub can't run the node's
//! claim command as it does on its own machines. The API ran the first
//! claim at launch and runs this one too. Without it a hub that restarted,
//! or whose claim ran out, holds no token the node takes and never reaches
//! the member again.
//!
//! # Invariants
//!
//! - The token is drawn here, sent only to the API, and returned to the
//!   fleet only once the API's answer names the machine the hub asked
//!   about: its name, its attested domain, the agent's label and a node of
//!   this protocol under that name. The fleet sends the token to that
//!   domain alone.
//! - Nothing is retried here: the node overwrites its claim, so a token the
//!   API did not confirm is simply never used.

use aura_config::BoxdToken;
use aura_core_protocol::cloud::{NodeClaimed, NODE_PROTOCOL};
use aura_launch::wire::{ClaimRequest, LaunchView, NodeToken, LAUNCH_PROTOCOL};

use super::super::bootstrap::is_slot_domain;
use super::super::{CloudResult, MachineInfo, ManagedProvider};
use super::request::Call;
use super::{fleet_token, random_bytes};
use crate::build_cache::is_build_id;
use crate::machine_env::NODE_PORT;
use crate::names::LABEL_AGENT;
use crate::CloudError;

/// The Aura API in use is older than node claims by launch.
fn too_old() -> CloudError {
    CloudError::Launch(Box::new(aura_launch::wire::LaunchFailure::new(
        aura_launch::wire::Phase::Claim,
        aura_launch::wire::Code::ServiceNotReady,
        aura_launch::wire::Next::ContactSupport,
        "The Aura API in use does not renew a cloud node's claim yet, so this app cannot \
             reach the machine again until the API is updated."
            .into(),
    )))
}

impl ManagedProvider {
    /// Have the API claim the node on `machine`, `agent`'s slot, with a
    /// new token; the token and what the node answered.
    ///
    /// # Errors
    /// When the API does not serve the claim yet, refuses it (the server's
    /// failure, as written), or answers for another machine.
    pub(crate) async fn reclaim_launched(
        &self,
        machine: &MachineInfo,
        agent: &str,
    ) -> CloudResult<(BoxdToken, NodeClaimed)> {
        if !self.capabilities().await.is_ok_and(|api| api.claim) {
            return Err(too_old());
        }
        let token = NodeToken::from_bytes(random_bytes());
        let request = ClaimRequest {
            protocol: LAUNCH_PROTOCOL,
            agent: agent.to_owned(),
            node_token: token.clone(),
        };
        tracing::info!(operation = "claim", machine = %machine.name, "asking the Aura API to claim the node again");
        let view = self.launch_call(Call::Claim, &request).await?;
        let claimed = confirmed(&view, machine, agent)?;
        Ok((fleet_token(&token), claimed))
    }
}

/// What the node answered, when `view` is the launch of `machine` for
/// `agent` at the domain the hub knows it by. The view's status is not
/// read: the API claims only a running machine, and a launch recorded
/// asleep whose machine was woken without it still reads as asleep.
fn confirmed(view: &LaunchView, machine: &MachineInfo, agent: &str) -> CloudResult<NodeClaimed> {
    let unconfirmed =
        || CloudError::UnconfirmedBootstrap("returned a claim for another machine".into());
    let theirs = view.machine.as_ref().ok_or_else(unconfirmed)?;
    let node = theirs.node.as_ref().ok_or_else(unconfirmed)?;
    let domain = theirs.domain.as_deref().unwrap_or_default();
    let ok = theirs.name == machine.name
        && domain == machine.domain
        && is_slot_domain(domain, &machine.name)
        && theirs.labels.get(LABEL_AGENT).map(String::as_str) == Some(agent)
        && node.node_id == machine.name
        && node.port == NODE_PORT
        && node.protocol == NODE_PROTOCOL
        && is_build_id(&node.build);
    if !ok {
        return Err(unconfirmed());
    }
    Ok(NodeClaimed {
        node_id: node.node_id.clone(),
        port: node.port,
        sealed: 0,
        protocol: node.protocol,
        tools: node.tools.clone(),
        build: Some(node.build.clone()),
        features: node.features.clone(),
    })
}
