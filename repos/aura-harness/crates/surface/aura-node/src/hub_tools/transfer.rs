//! [`NodeTransferTool`]: a Render Network transfer this machine runs
//! itself (phase R4 of `docs/render-network-and-vault.md`). The bytes
//! live here, so the machine checks the archive or the disk in its own
//! workspace and moves them; each step that needs the token goes up the
//! hub socket as an integration call of the same tool, and the hub
//! answers with presigned URLs. No token reaches this machine.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use aura_core_protocol::cloud::{HubTool, NodeTransfer};
use aura_core_types::{AgentId, ToolDefinition, ToolResult};
use aura_exec_tools::render_network::node::{self, HubLink, NodeCall};
use aura_exec_tools::{Tool, ToolContext, ToolError};

use super::HubCalls;

/// One hub tool, called with a step, for one agent.
struct Link {
    calls: Arc<HubCalls>,
    agent: String,
    tool: String,
    timeout: Duration,
}

#[async_trait]
impl HubLink for Link {
    async fn ask(&self, args: serde_json::Value) -> Result<serde_json::Value, String> {
        self.calls
            .call(&self.agent, &self.tool, args, self.timeout)
            .await
    }
}

/// A transfer tool run on this machine for the session's own agent.
pub(crate) struct NodeTransferTool {
    calls: Arc<HubCalls>,
    spec: HubTool,
    agent: AgentId,
    kind: NodeTransfer,
}

impl NodeTransferTool {
    /// `spec`, whose transfer is `kind`, for `agent` through `calls`.
    pub(crate) const fn new(
        calls: Arc<HubCalls>,
        spec: HubTool,
        agent: AgentId,
        kind: NodeTransfer,
    ) -> Self {
        Self {
            calls,
            spec,
            agent,
            kind,
        }
    }

    fn node_call(&self, ctx: &ToolContext) -> NodeCall {
        let agent = self.agent.to_hex();
        let link = Link {
            calls: Arc::clone(&self.calls),
            agent: agent.clone(),
            tool: self.spec.name.clone(),
            timeout: Duration::from_millis(self.spec.timeout_ms),
        };
        NodeCall {
            link: Arc::new(link),
            transfers: Arc::clone(self.calls.transfers()),
            agent,
            workspace: ctx.sandbox.root().to_path_buf(),
        }
    }
}

#[async_trait]
impl Tool for NodeTransferTool {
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
        if ctx
            .caller_agent_id
            .is_some_and(|caller| caller != self.agent)
        {
            return Err(ToolError::ExternalToolError(format!(
                "{} runs only for this machine's own agent",
                self.spec.name
            )));
        }
        let call = self.node_call(ctx);
        let answer = match self.kind {
            NodeTransfer::Upload => node::upload(call, &args).await,
            NodeTransfer::Download => node::download(call, &args).await,
            NodeTransfer::Status => node::status(&call.transfers, &call.agent, &args),
        }
        .map_err(ToolError::ExternalToolError)?;
        let text = serde_json::to_string(&answer)
            .map_err(|error| ToolError::Serialization(error.to_string()))?;
        Ok(ToolResult::success(self.spec.name.clone(), text))
    }
}
