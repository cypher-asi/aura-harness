//! Claiming a machine that runs no agent: the merge queue runner's
//! (`crate::queue_runner`) and the build provider's. It is keyed by its
//! name, not by an agent, and gets no seals, plans or owner: only fresh
//! tokens, the repository's git access, its public URL and its role,
//! which limits its node token to the queue and build routes it serves
//! (`docs/cloud-isolation.md` I6).
//!
//! ## Invariants
//!
//! - Its token opens its node for [`NODE_TOKEN_LIFE`]. The fleet keeps
//!   each such claim and claims the machine again after
//!   [`RECLAIM_AFTER`] while it runs ([`VmFleet::renew_machine_claims`]).
//! - Every claim of a machine swaps its new token into the same
//!   [`NodeToken`], so a client made from an earlier claim (the app's
//!   runner link) calls with the new one and isn't cut off.
//! - Claims of one machine go one at a time, through its claim gate: two
//!   at once would leave the node holding a token other than the cell's.

use std::time::Instant;

use aura_core_protocol::cloud::{GitClaim, NodeClaim, NodeClaimed, NodeRole};

use super::{random_token, NodeToken, VmFleet, NODE_TOKEN_LIFE, RECLAIM_AFTER};
use crate::error::CloudResult;
use crate::provider::{MachineInfo, MachineStatus};

/// A machine claim the fleet renews.
pub(super) struct MachineClaim {
    git: Option<GitClaim>,
    role: NodeRole,
    token: NodeToken,
    /// When its node took [`Self::token`]'s latest token
    pub(super) claimed_at: Instant,
}

impl VmFleet {
    /// Claim `machine`'s node as `role` with fresh tokens and `git`, its
    /// domain pinned to the node first ([`Self::pin_domain`], only logged
    /// when it fails); returns what it answered and the token the hub
    /// calls it with from now on, the same cell as at its earlier claims.
    ///
    /// # Errors
    ///
    /// When the claim command fails or answers something unreadable; the
    /// token is then left as it was.
    pub async fn claim_machine(
        &self,
        machine: &MachineInfo,
        git: Option<GitClaim>,
        role: NodeRole,
    ) -> CloudResult<(NodeClaimed, NodeToken)> {
        let gate = self.claim_gate(&machine.name);
        let _one_at_a_time = gate.lock().await;
        if let Err(err) = self.pin_domain(&machine.name).await {
            tracing::warn!(machine = %machine.name, error = %err, "could not pin the machine's domain to its node");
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
            git: git.clone(),
            public_url: Some(machine.url()),
            role: Some(role),
            expires_in_secs: Some(NODE_TOKEN_LIFE.as_secs()),
        };
        let token = self.machine_token(&machine.name, &node_token);
        let renewal = token.renewal().await;
        let claimed = self.send_claim(machine, &claim).await?;
        renewal.took(node_token);
        self.machine_claims.lock().insert(
            machine.name.clone(),
            MachineClaim {
                git,
                role,
                token: token.clone(),
                claimed_at: Instant::now(),
            },
        );
        Ok((claimed, token))
    }

    /// The token cell of `machine`'s earlier claims; a new one holding
    /// `fresh` for a machine not claimed this hub run.
    fn machine_token(&self, machine: &str, fresh: &aura_config::BoxdToken) -> NodeToken {
        self.machine_claims.lock().get(machine).map_or_else(
            || NodeToken::new(fresh.clone()),
            |claim| claim.token.clone(),
        )
    }

    /// The machines this fleet holds a claim of (the merge queue runner,
    /// the build provider), by name.
    pub(crate) fn claimed_machine_names(&self) -> Vec<String> {
        self.machine_claims.lock().keys().cloned().collect()
    }

    /// Claim again every running machine whose claim is older than
    /// [`RECLAIM_AFTER`], before its token runs out; returns the machines
    /// claimed. A machine on standby keeps its node and is looked at next
    /// time; a hibernated or stopped one lost its node's claim with the
    /// node, and a gone one is forgotten: its next start claims it anew.
    pub async fn renew_machine_claims(&self) -> Vec<String> {
        let stale: Vec<(String, Option<GitClaim>, NodeRole)> = (self.machine_claims.lock())
            .iter()
            .filter(|(_, claim)| claim.claimed_at.elapsed() >= RECLAIM_AFTER)
            .map(|(name, claim)| (name.clone(), claim.git.clone(), claim.role))
            .collect();
        let mut renewed = Vec::new();
        for (name, git, role) in stale {
            let info = match self.provider.get(&name).await {
                Ok(Some(info)) => info,
                Ok(None) => {
                    self.machine_claims.lock().remove(&name);
                    continue;
                }
                Err(error) => {
                    tracing::warn!(machine = %name, %error, "could not look up a machine whose claim is due; tried again later");
                    continue;
                }
            };
            match info.status {
                MachineStatus::Running => match self.claim_machine(&info, git, role).await {
                    Ok(_) => renewed.push(name),
                    Err(error) => {
                        tracing::warn!(machine = %name, %error, "could not renew the machine's claim; tried again later");
                    }
                },
                MachineStatus::Hibernated | MachineStatus::Stopped => {
                    self.machine_claims.lock().remove(&name);
                }
                _ => {}
            }
        }
        renewed
    }
}
