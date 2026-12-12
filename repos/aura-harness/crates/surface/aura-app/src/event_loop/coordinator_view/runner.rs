//! Coordinator-only placement control for the channel's merge queue.

use crate::agent_definitions::QUEUE_RUNNER_TOOL_NAME;
use crate::event_loop::{channels, factory::service::switch_runner, HubLink};
use async_trait::async_trait;
use aura_core_types::{ToolDefinition, ToolResult};
use aura_exec_tools::{Tool, ToolContext, ToolError};
use aura_ui::events::ChannelSummary;
use serde::Deserialize;
use serde_json::{json, Value};

pub(crate) fn definition() -> ToolDefinition {
    ToolDefinition::new(
        QUEUE_RUNNER_TOOL_NAME,
        "Query your channel repository's merge queue runner with {}. Set cloud to true to run \
         it in the cloud, or false to run it locally. Channels sharing the queue share its runner.",
        json!({
            "type": "object",
            "properties": {"cloud": {"type": "boolean"}},
            "additionalProperties": false
        }),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    cloud: Option<bool>,
}

fn channel_id(channels: Vec<ChannelSummary>, caller: &str) -> Result<String, String> {
    channels
        .into_iter()
        .find(|c| !c.archived && c.coordinator_id == caller)
        .map(|c| c.id)
        .ok_or_else(|| "only an active channel's coordinator can manage its runner".into())
}

/// `queue_runner`.
pub struct QueueRunnerTool {
    link: HubLink,
}

impl QueueRunnerTool {
    #[must_use]
    pub fn new(link: HubLink) -> Self {
        Self { link }
    }

    async fn run(&self, ctx: &ToolContext, args: Args) -> Result<String, String> {
        let caller = ctx.caller_agent_id.ok_or("missing caller identity")?;
        let hub = self.link.hub().ok_or("channel hub unavailable")?;
        let channels = channels::channel_summaries(&hub)
            .await
            .map_err(|error| error.to_string())?;
        let channel_id = channel_id(channels, &caller.to_hex())?;
        switch_runner(&channel_id, args.cloud, None).await
    }
}

#[async_trait]
impl Tool for QueueRunnerTool {
    fn name(&self) -> &str {
        QUEUE_RUNNER_TOOL_NAME
    }

    fn definition(&self) -> ToolDefinition {
        definition()
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolResult, ToolError> {
        let args = serde_json::from_value(args)
            .map_err(|e| ToolError::InvalidArguments(format!("queue_runner: {e}")))?;
        Ok(match self.run(ctx, args).await {
            Ok(answer) => ToolResult::success(QUEUE_RUNNER_TOOL_NAME, answer),
            Err(why) => ToolResult::failure(QUEUE_RUNNER_TOOL_NAME, format!("queue_runner: {why}")),
        })
    }
}
