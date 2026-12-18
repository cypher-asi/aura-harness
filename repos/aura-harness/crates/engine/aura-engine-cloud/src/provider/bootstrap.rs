//! A managed server allocates from its own finite roster and owns the claim.

use async_trait::async_trait;
use aura_config::BoxdToken;
use aura_core_protocol::cloud::NodeClaimed;

use super::MachineInfo;
use crate::error::CloudResult;

/// One running agent slot with a verified claim for the requested identity.
/// The token belongs only to this slot and is never persisted.
pub struct BootstrappedAgent {
    /// The slot whose domain serves the node.
    pub machine: MachineInfo,
    /// What the current-protocol node answered when claimed as an agent.
    pub claimed: NodeClaimed,
    /// Bearer for this node, not the user's fleet API credential.
    pub node_token: BoxdToken,
}

/// Server-authorized startup, instead of client-side create/configure/exec.
#[async_trait]
pub trait ManagedBootstrap: Send + Sync {
    /// Cancel only the allocation attested by this bootstrap receipt.
    ///
    /// # Errors
    /// Refuse to cancel a machine without its matching in-memory launch. Never retry by name.
    async fn cancel(&self, machine: &MachineInfo) -> CloudResult<()>;

    /// The client's part of the start is done: the node is registered, its
    /// workspace synced at `commit` (40 or 64 hex) and probed. Only a
    /// launched machine has anything to confirm.
    ///
    /// # Errors
    /// When the API could not record it; the machine stays usable.
    async fn ready(&self, _machine: &MachineInfo, _commit: &str) -> CloudResult<()> {
        Ok(())
    }

    /// Issue a short-lived gateway-only grant for a verified slot.
    ///
    /// # Errors
    /// Refuse an unverified, stale or inaccessible slot.
    async fn gateway_token(&self, machine: &MachineInfo) -> CloudResult<BoxdToken>;

    /// Allocate only within the user's finite roster, start a fresh node on
    /// the pinned artifact and return its validated identity and credentials.
    ///
    /// # Errors
    /// Refuse unsupported or occupied slots, failed claims and invalid replies.
    async fn bootstrap(
        &self,
        name: &str,
        agent: &str,
        owner: &str,
        install: &str,
        model: Option<&str>,
    ) -> CloudResult<BootstrappedAgent>;
}
