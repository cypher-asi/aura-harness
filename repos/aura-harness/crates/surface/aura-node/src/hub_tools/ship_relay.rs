//! [`HubShipRelay`]: the hub as the publisher of what this machine's
//! agent ships.
//!
//! A managed machine's workspace has no `origin`, so `git_ship` can't
//! push from here. It asks the hub, over the mesh link the integration
//! calls use, to take the branch and push it
//! ([`SHIP_HOME_CALL`]). The ship fails with what the hub answered, or
//! with why it could not be asked: no link (the app is closed), or an
//! app from before the call, which answers it as a tool it doesn't know.
//!
//! The workspace can't fetch the merge queue's target either. Before a
//! ship and a new task, the git tools ask the hub for its newest commits
//! the same way ([`TARGET_HOME_CALL`]); the hub uploads them to this
//! node (`handlers/cloud/target.rs`) and answers the target's commit.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use aura_core_protocol::cloud::{
    ShipHome, ShippedHome, TargetHome, TargetSent, SHIP_HOME_CALL, SHIP_HOME_SECS,
    TARGET_HOME_CALL, TARGET_HOME_SECS,
};
use aura_core_types::AgentId;
use aura_exec_tools::git_tool::ShipRelay;

use super::HubCalls;

/// Publishes the session's own agent's branches through the hub.
pub(crate) struct HubShipRelay {
    calls: Arc<HubCalls>,
    agent: AgentId,
}

impl HubShipRelay {
    /// A relay for `agent` over `calls`.
    pub(crate) const fn new(calls: Arc<HubCalls>, agent: AgentId) -> Self {
        Self { calls, agent }
    }
}

#[async_trait]
impl ShipRelay for HubShipRelay {
    async fn publish(&self, branch: &str, head: &str) -> Result<Option<String>, String> {
        let asked = ShipHome {
            branch: branch.to_string(),
            head: head.to_string(),
        };
        let args = serde_json::to_value(asked).map_err(|err| err.to_string())?;
        let limit = Duration::from_secs(SHIP_HOME_SECS);
        let answer = self
            .calls
            .call(&self.agent.to_hex(), SHIP_HOME_CALL, args, limit)
            .await?;
        let done: ShippedHome = serde_json::from_value(answer)
            .map_err(|_| "the app's answer to the ship could not be read".to_string())?;
        Ok(done.remote)
    }

    async fn latest_target(&self, target: &str, have: &str) -> Result<Option<String>, String> {
        let asked = TargetHome {
            target: target.to_string(),
            have: have.to_string(),
        };
        let args = serde_json::to_value(asked).map_err(|err| err.to_string())?;
        let limit = Duration::from_secs(TARGET_HOME_SECS);
        let answer = self
            .calls
            .call(&self.agent.to_hex(), TARGET_HOME_CALL, args, limit)
            .await?;
        let sent: TargetSent = serde_json::from_value(answer)
            .map_err(|_| "the app's answer about the target could not be read".to_string())?;
        Ok(Some(sent.tip))
    }
}
