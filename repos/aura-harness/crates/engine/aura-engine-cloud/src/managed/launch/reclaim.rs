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
use aura_core_protocol::cloud::NodeClaimed;
use aura_launch::wire::{ClaimRequest, NodeToken, LAUNCH_PROTOCOL};

use super::super::{CloudResult, MachineInfo, ManagedProvider};
use super::request::Call;
use super::{fleet_token, random_bytes, receipt};
use crate::build_cache::is_sha256;
use crate::names::LABEL_AGENT;
use crate::CloudError;

fn refused(message: &str) -> CloudError {
    CloudError::Rpc {
        op: "claim",
        code: "Unimplemented".into(),
        message: message.into(),
    }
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
        if !self.capabilities().await?.is_some_and(|api| api.claim) {
            return Err(refused(
                "the Aura API does not renew a cloud node's claim yet, so this app can't reach \
                 the machine again; it needs the API update that serves it",
            ));
        }
        let generation = machine
            .labels
            .get("aura.generation")
            .filter(|value| is_sha256(value))
            .ok_or_else(|| {
                CloudError::UnconfirmedBootstrap("missing the allocation generation".into())
            })?;
        let token = NodeToken::from_bytes(random_bytes());
        let request = ClaimRequest {
            protocol: LAUNCH_PROTOCOL,
            agent: agent.to_owned(),
            expected_generation: Some(generation.clone()),
            node_token: token.clone(),
        };
        tracing::info!(operation = "claim", machine = %machine.name, "asking the Aura API to claim the node again");
        let view = self.launch_call(Call::Claim, &request).await?;
        // The server checks the actual VM is running. Its launch record
        // may still say sleeping after a wake by a restarted hub.
        let confirmed = receipt::bound(&view, machine)?;
        if confirmed.labels.get(LABEL_AGENT).map(String::as_str) != Some(agent) {
            return Err(CloudError::UnconfirmedBootstrap(
                "returned a claim for another agent".into(),
            ));
        }
        Ok((fleet_token(&token), receipt::claim(confirmed)?))
    }
}
