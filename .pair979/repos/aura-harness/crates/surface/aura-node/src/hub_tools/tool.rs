//! [`HubIntegrationTool`]: one hub tool as an agent tool on this node.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use aura_agent_kernel::ToolModeClass;
use aura_core_protocol::cloud::HubTool;
use aura_core_types::{AgentId, ToolDefinition, ToolResult};
use aura_exec_tools::{Tool, ToolContext, ToolError};

use super::HubCalls;

/// One integration tool the hub runs, for the session's own agent.
pub(crate) struct HubIntegrationTool {
    calls: Arc<HubCalls>,
    spec: HubTool,
    agent: AgentId,
}

impl HubIntegrationTool {
    /// `spec`, called through `calls` for `agent`.
    pub(crate) const fn new(calls: Arc<HubCalls>, spec: HubTool, agent: AgentId) -> Self {
        Self { calls, spec, agent }
    }
}

/// The mode class of `tool`: a read-only tool is an invocation, which
/// plan and ask mode allow; the rest are network calls.
pub(crate) const fn mode_class(tool: &HubTool) -> ToolModeClass {
    if tool.read_only {
        ToolModeClass::Invoke
    } else {
        ToolModeClass::Network
    }
}

#[async_trait]
impl Tool for HubIntegrationTool {
    fn name(&self) -> &str {
        &self.spec.name
    }

    fn definition(&self) -> ToolDefinition {
        ToolDefinition::new(
            &self.spec.name,
            &self.spec.description,
            self.spec.input_schema.clone(),
        )
    }

    async fn execute(
        &self,
        ctx: &ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        // The hub runs calls only for the machine's own agent.
        if ctx
            .caller_agent_id
            .is_some_and(|caller| caller != self.agent)
        {
            return Err(ToolError::ExternalToolError(format!(
                "{} runs only for this machine's own agent",
                self.spec.name
            )));
        }
        let timeout = Duration::from_millis(self.spec.timeout_ms);
        let answer = self
            .calls
            .call(&self.agent.to_hex(), &self.spec.name, args, timeout)
            .await
            .map_err(ToolError::ExternalToolError)?;
        let text = serde_json::to_string(&answer)
            .map_err(|error| ToolError::Serialization(error.to_string()))?;
        Ok(ToolResult::success(self.spec.name.clone(), text))
    }
}
