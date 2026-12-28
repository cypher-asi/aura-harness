//! A managed server allocates from its own finite roster and owns the claim.

use async_trait::async_trait;
use aura_config::BoxdToken;
use aura_core_protocol::cloud::NodeClaimed;

use super::MachineInfo;
use crate::boot::BootReporter;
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
    /// Refuse absent, stale or unverifiable generations. Never retry by name.
    async fn cancel(&self, machine: &MachineInfo) -> CloudResult<()>;

    /// The node is verified. Confirm a launched machine with the server
    /// before publishing it to the fleet.
    ///
    /// # Errors
    /// On a refusal or ambiguous result, withhold publication and keep
    /// the machine for reconciliation.
    async fn ready(&self, _machine: &MachineInfo) -> CloudResult<()> {
        Ok(())
    }

    /// Wait for a restored node to serve requests before renewing its claim.
    /// Providers whose wake is synchronous need no separate probe.
    ///
    /// # Errors
    /// The slot is invalid or the node did not become ready in time.
    async fn wait_for_node(&self, _machine: &MachineInfo) -> CloudResult<()> {
        Ok(())
    }

    /// Have the server give the node on `machine`, `agent`'s running slot,
    /// a new token, and return it with what the node answered. This is
    /// how a hub that holds no token the node takes (it restarted, or the
    /// claim ran out) reaches a slot again: it has no shell there to run
    /// the claim itself.
    ///
    /// # Errors
    /// When the server has no launch of `agent`'s, its machine is not the
    /// one given or is not running, or the node did not take the claim.
    async fn reclaim(
        &self,
        machine: &MachineInfo,
        agent: &str,
    ) -> CloudResult<(BoxdToken, NodeClaimed)>;

    /// Issue a short-lived gateway-only grant for a verified slot.
    ///
    /// # Errors
    /// Refuse an unverified, stale or inaccessible slot.
    async fn gateway_token(&self, machine: &MachineInfo) -> CloudResult<BoxdToken>;

    /// The model refused `agent`'s new machine for a usage limit of the
    /// plan account its launch was given: a later launch takes another
    /// account while this one is thought to be out. Does nothing where
    /// the launch chooses no account.
    fn model_limited(&self, _agent: &str) {}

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

    /// Bootstrap with live progress for the create stage.
    ///
    /// # Errors
    /// The same errors as [`Self::bootstrap`].
    async fn bootstrap_with_reporter(
        &self,
        name: &str,
        agent: &str,
        owner: &str,
        install: &str,
        model: Option<&str>,
        _boot: &BootReporter,
    ) -> CloudResult<BootstrappedAgent> {
        self.bootstrap(name, agent, owner, install, model).await
    }
}
