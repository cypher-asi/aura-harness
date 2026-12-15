//! Keeping each machine's domain on its node ([`crate::proxy_port`]): a
//! new agent machine's is pinned as it is set up, one made before as its
//! node is next claimed, the queue runner's at its claim, and one boxd
//! moved anyway when a turn can't reach the node ([`super::Revival`]).

use crate::error::CloudResult;
use crate::machine_env::NODE_PORT;
use crate::proxy_port::ProxyPort;

use super::VmFleet;

impl VmFleet {
    /// Pin `machine`'s domain to its node's port; where it pointed before,
    /// when boxd said. A domain boxd had sent elsewhere is logged.
    ///
    /// # Errors
    ///
    /// When boxd doesn't pin it.
    pub(super) async fn pin_domain(&self, machine: &str) -> CloudResult<Option<ProxyPort>> {
        let before = self.provider.pin_proxy_port(machine, NODE_PORT).await?;
        match before {
            Some(was) if was.is_pinned_to(NODE_PORT) => {}
            Some(was) if was.port != u32::from(NODE_PORT) => {
                tracing::warn!(%machine, %was, "boxd had sent the machine's domain off its node; pinned it back to the node's port");
            }
            _ => {
                tracing::info!(%machine, port = NODE_PORT, "pinned the machine's domain to its node's port");
            }
        }
        Ok(before)
    }

    /// [`Self::pin_domain`] for `agent`'s machine `machine`, noted so its
    /// claims leave it be.
    ///
    /// # Errors
    ///
    /// When boxd doesn't pin it.
    pub(super) async fn pin_agent_domain(
        &self,
        agent: &str,
        machine: &str,
    ) -> CloudResult<Option<ProxyPort>> {
        let before = self.pin_domain(machine).await?;
        if let Some(entry) = self.machines.lock().get_mut(agent) {
            entry.domain_pinned = true;
        }
        Ok(before)
    }

    /// [`Self::pin_agent_domain`] unless done this hub run: a machine made
    /// before domains were pinned, or whose pin failed as it was set up,
    /// catches up at its next claim. A failure is only logged.
    pub(super) async fn ensure_domain(&self, agent: &str, machine: &str) {
        let pinned = self
            .machines
            .lock()
            .get(agent)
            .is_none_or(|entry| entry.domain_pinned);
        if pinned {
            return;
        }
        if let Err(err) = self.pin_agent_domain(agent, machine).await {
            tracing::warn!(%agent, %machine, error = %err, "could not pin the machine's domain to its node; its next claim tries again");
        }
    }
}
