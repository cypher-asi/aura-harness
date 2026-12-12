//! Claiming a machine that runs no agent: the merge queue runner's
//! (`crate::queue_runner`). It is keyed by its name, not by an agent, and
//! gets no seals, plans or owner: only fresh tokens, the repository's git
//! access, its public URL and its role, which limits its node token to
//! the queue and build routes it serves (`docs/cloud-isolation.md` I6).
//! Its token has no expiry yet: the app's runner link holds it for as
//! long as the runner runs, and a re-claim would cut that link.

use aura_config::BoxdToken;
use aura_core_protocol::cloud::{GitClaim, NodeClaim, NodeClaimed, NodeRole};

use super::{random_token, VmFleet};
use crate::error::CloudResult;
use crate::provider::MachineInfo;

impl VmFleet {
    /// Claim `machine`'s node as `role` with fresh tokens and `git`, its domain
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
        role: NodeRole,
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
            role: Some(role),
            expires_in_secs: None,
        };
        let claimed = self.send_claim(machine, &claim).await?;
        Ok((claimed, node_token))
    }
}
