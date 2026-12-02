//! Claiming a machine that runs no agent: the merge queue runner's
//! (`crate::queue_runner`). It is keyed by its name, not by an agent, and
//! gets no seals, plans or owner: only fresh tokens, the repository's git
//! access and its public URL.

use aura_config::BoxdToken;
use aura_core_protocol::cloud::{GitClaim, NodeClaim, NodeClaimed};

use super::{random_token, VmFleet};
use crate::error::CloudResult;
use crate::provider::MachineInfo;

impl VmFleet {
    /// Claim `machine`'s node with fresh tokens and `git`, its domain
    /// pinned to the node first ([`Self::pin_domain`], only logged when it
    /// fails); returns what it answered and the token the hub calls it with
    /// from now on.
    ///
    /// # Errors
    ///
    /// When the claim command fails or answers something unreadable.
    pub async fn claim_machine(
        &self,
        machine: &MachineInfo,
        git: Option<GitClaim>,
    ) -> CloudResult<(NodeClaimed, BoxdToken)> {
        if let Err(err) = self.pin_domain(&machine.name).await {
            tracing::warn!(machine = %machine.name, error = %err, "could not pin the queue runner's domain to its node");
        }
        let node_token = random_token();
        let claim = NodeClaim {
            vault_env: Vec::new(),
            node_id: machine.name.clone(),
            node_token: node_token.expose().to_string(),
            mesh_token: random_token().expose().to_string(),
            seal: Vec::new(),
            owner: None,
            plans: Vec::new(),
            git,
            public_url: Some(machine.url()),
        };
        let claimed = self.send_claim(machine, &claim).await?;
        Ok((claimed, node_token))
    }
}
