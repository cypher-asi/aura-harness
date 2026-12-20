//! Integration tools cloud agents call through the hub (phase C2 of
//! `docs/render-network-and-vault.md`).
//!
//! The app hands the hub its integrations ([`HubIntegrations`]). Each
//! turn's run request lists the tools the agent may use
//! ([`CloudHub::integration_tools`]); the node sends each call up the
//! agent's mesh link, and [`CloudHub::take_integration_call`] runs it
//! here, with the credential, limits and ledger the hub keeps, and
//! answers on the same link.
//!
//! The app's own tools for cloud agents (a member's channel post) go the
//! same way ([`CloudHub::set_app_tools`]): listed beside the
//! integrations, and a call runs on whichever offers its tool.
//!
//! One call is the hub's own and no tool of an agent's: a node asking to
//! have a branch published that its agent shipped where there is no
//! `origin` ([`SHIP_HOME_CALL`], [`CloudHub::ship_home`]). It passes the
//! same checks and needs no integrations.
//!
//! ## Invariants
//!
//! - A call runs only for the link's own agent, placed by the user
//!   signed in here; any other is refused.
//! - Arguments over [`MAX_CALL_ARGS_BYTES`] and results over
//!   [`MAX_CALL_RESULT_BYTES`] are refused; at most
//!   [`MAX_CALLS_IN_FLIGHT`] calls per agent run at once.
//! - Neither arguments nor results are logged: only the agent, the tool,
//!   the outcome and the time.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use async_trait::async_trait;
use aura_core_protocol::cloud::{
    HubTool, IntegrationCall, IntegrationResult, MeshFrame, MAX_CALL_ARGS_BYTES,
    MAX_CALL_RESULT_BYTES, SHIP_HOME_CALL,
};
use aura_core_types::AgentId;
use parking_lot::Mutex;

use super::CloudHub;
use crate::names;

/// Most integration calls one agent may have running at once.
pub const MAX_CALLS_IN_FLIGHT: usize = 8;

/// The app's integrations, as the hub runs them for cloud agents.
#[async_trait]
pub trait HubIntegrations: Send + Sync {
    /// The tools agent `agent` (hex) may call from its machine now.
    fn tools_for(&self, agent: &str) -> Vec<HubTool>;

    /// Run `tool` (its agent-facing name) with `args` for `agent`.
    ///
    /// # Errors
    ///
    /// Why it was refused or failed, for the agent to read.
    async fn call(
        &self,
        agent: &str,
        tool: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, String>;
}

/// The hub's integrations, the app's own hub tools, and the calls each
/// agent has running.
#[derive(Default)]
pub(super) struct IntegrationCalls {
    integrations: Mutex<Option<Arc<dyn HubIntegrations>>>,
    /// The app's own tools for cloud agents (a member's channel post):
    /// run as integrations are, but credential-free
    app_tools: Mutex<Option<Arc<dyn HubIntegrations>>>,
    in_flight: Mutex<HashMap<String, usize>>,
}

/// One running call's place in its agent's count, given back when it ends.
struct InFlight {
    hub: Arc<CloudHub>,
    agent: String,
}

impl Drop for InFlight {
    fn drop(&mut self) {
        let mut counts = self.hub.integration_calls.in_flight.lock();
        if let Some(count) = counts.get_mut(&self.agent) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                counts.remove(&self.agent);
            }
        }
    }
}

impl CloudHub {
    /// Run cloud agents' integration calls through `integrations` from
    /// now on.
    pub fn set_integrations(&self, integrations: Arc<dyn HubIntegrations>) {
        *self.integration_calls.integrations.lock() = Some(integrations);
    }

    fn integrations(&self) -> Option<Arc<dyn HubIntegrations>> {
        self.integration_calls.integrations.lock().clone()
    }

    /// Run the app's own tools for cloud agents through `tools` from now
    /// on, beside its integrations: listed in each turn and called the
    /// same way.
    pub fn set_app_tools(&self, tools: Arc<dyn HubIntegrations>) {
        *self.integration_calls.app_tools.lock() = Some(tools);
    }

    fn app_tools(&self) -> Option<Arc<dyn HubIntegrations>> {
        self.integration_calls.app_tools.lock().clone()
    }

    /// Where a call of `tool` for `hex` runs: the app's own tools when
    /// they offer it, else the integrations.
    fn source_of(&self, hex: &str, tool: &str) -> Option<Arc<dyn HubIntegrations>> {
        let app = self
            .app_tools()
            .filter(|app| app.tools_for(hex).iter().any(|t| t.name == tool));
        app.or_else(|| self.integrations())
    }

    /// The integration tools `hex`'s turn offers, but for `tools_off`,
    /// with the app's own: none for an agent another user placed.
    #[must_use]
    pub fn integration_tools(&self, hex: &str, tools_off: &[String]) -> Vec<HubTool> {
        if !self.placed_by_current_user(hex) {
            return Vec::new();
        }
        let mut tools: Vec<HubTool> = [self.integrations(), self.app_tools()]
            .into_iter()
            .flatten()
            .flat_map(|source| source.tools_for(hex))
            .collect();
        tools.retain(|tool| !tools_off.contains(&tool.name));
        tools
    }

    /// Whether `hex` was placed by the user signed in here (or this
    /// computer's local profile, after a sign-in), whose credentials the
    /// integrations hold.
    pub(super) fn placed_by_current_user(&self, hex: &str) -> bool {
        let Some(owner) = AgentId::from_hex(hex).ok().and_then(|a| self.owner_of(a)) else {
            return false;
        };
        let current = self.current_owner();
        names::one_operator(
            &current,
            &names::owner_tag(&owner),
            &names::owner_tag(&current),
        )
    }

    /// Run `call`, sent on `hex`'s link, and answer on that link. A
    /// refused call is answered at once.
    pub(super) fn take_integration_call(self: &Arc<Self>, hex: &str, call: IntegrationCall) {
        let call_id = call.call_id;
        let started = match self.start_call(hex, &call) {
            Ok(started) => started,
            Err(why) => {
                tracing::info!(agent = %hex, tool = %call.tool, %why, "refused an integration call");
                self.answer(hex, IntegrationResult::failed(call_id, why));
                return;
            }
        };
        self.fleet.touch(hex);
        let hub = Arc::clone(self);
        let hex = hex.to_string();
        tokio::spawn(async move {
            let (source, _in_flight) = started;
            let clock = Instant::now();
            let outcome = match source {
                Some(integrations) => integrations.call(&hex, &call.tool, call.args).await,
                None => hub.ship_home_call(&hex, call.args).await,
            };
            let result = match outcome {
                Ok(value) => bounded(call_id, value),
                Err(why) => IntegrationResult::failed(call_id, why),
            };
            tracing::info!(
                agent = %hex,
                tool = %call.tool,
                ok = result.error.is_none(),
                ms = u64::try_from(clock.elapsed().as_millis()).unwrap_or(u64::MAX),
                "ran an integration call for a cloud agent"
            );
            hub.answer(&hex, result);
        });
    }

    /// The checks before a call runs: its agent, its size, the
    /// integrations, and a place among the agent's calls. No source is
    /// the hub's own call ([`SHIP_HOME_CALL`]).
    fn start_call(
        self: &Arc<Self>,
        hex: &str,
        call: &IntegrationCall,
    ) -> Result<(Option<Arc<dyn HubIntegrations>>, InFlight), String> {
        if call.agent != hex {
            return Err("a machine may call integrations only for its own agent".to_string());
        }
        if !self.placed_by_current_user(hex) {
            return Err("this agent belongs to another user of the app".to_string());
        }
        let size = serde_json::to_vec(&call.args).map_or(usize::MAX, |bytes| bytes.len());
        if size > MAX_CALL_ARGS_BYTES {
            return Err(format!(
                "the arguments are {size} bytes; integration calls take at most \
                 {MAX_CALL_ARGS_BYTES}"
            ));
        }
        let integrations = if call.tool == SHIP_HOME_CALL {
            None
        } else {
            let source = self.source_of(hex, &call.tool);
            Some(source.ok_or_else(|| "the app has no integrations for cloud agents".to_string())?)
        };
        let mut counts = self.integration_calls.in_flight.lock();
        let count = counts.entry(hex.to_string()).or_default();
        if *count >= MAX_CALLS_IN_FLIGHT {
            return Err(format!(
                "{MAX_CALLS_IN_FLIGHT} integration calls are already running for this agent; \
                 wait for one to end"
            ));
        }
        *count += 1;
        let in_flight = InFlight {
            hub: Arc::clone(self),
            agent: hex.to_string(),
        };
        Ok((integrations, in_flight))
    }

    /// Send `result` down `hex`'s link; a link gone since drops it, and
    /// the node has failed the call already.
    fn answer(&self, hex: &str, result: IntegrationResult) {
        let sent = self.links.lock().get(hex).is_some_and(|link| {
            link.frames
                .send(MeshFrame::IntegrationResult(result))
                .is_ok()
        });
        if !sent {
            tracing::debug!(agent = %hex, "the link closed before an integration call's answer");
        }
    }
}

/// `value` as the call's result, or an error when it is over
/// [`MAX_CALL_RESULT_BYTES`].
fn bounded(call_id: u64, value: serde_json::Value) -> IntegrationResult {
    let size = serde_json::to_vec(&value).map_or(usize::MAX, |bytes| bytes.len());
    if size > MAX_CALL_RESULT_BYTES {
        return IntegrationResult::failed(
            call_id,
            format!(
                "the result is {size} bytes, over the {MAX_CALL_RESULT_BYTES} a call may return; \
                 ask for less (a filter, a limit or one item)"
            ),
        );
    }
    IntegrationResult::done(call_id, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_over_the_limit_becomes_an_error() {
        let small = bounded(1, serde_json::json!({"ok": true}));
        assert!(small.error.is_none());
        let big = bounded(2, serde_json::json!("x".repeat(MAX_CALL_RESULT_BYTES)));
        assert!(big.result.is_none());
        assert!(big.error.unwrap().contains("ask for less"));
    }
}
