//! Who the harness says a prompt is from, for the agents it knows.
//!
//! # Invariant
//!
//! An agent's origin is built from the registry entry of the agent the
//! harness itself named as the sender (a subtask's parent, an inbox
//! message's authenticated caller), never from anything that agent
//! wrote.

use super::subagents::lock;
use super::AgentHub;
use aura_core_types::{AgentId, PromptOrigin};

/// The origin of a message `agent` sent: its code (else its name) and
/// name, as the registry has them.
pub(crate) fn agent_origin(hub: &AgentHub, agent: AgentId) -> PromptOrigin {
    let registry = lock(&hub.registry);
    let hex = agent.to_hex();
    match registry.find(agent) {
        Some(found) => {
            let code = found.code.as_deref().unwrap_or(&found.name);
            PromptOrigin::agent(Some(hex), code, &found.name)
        }
        None => {
            let short: String = hex.chars().take(8).collect();
            PromptOrigin::agent(Some(hex), &short, "")
        }
    }
}
