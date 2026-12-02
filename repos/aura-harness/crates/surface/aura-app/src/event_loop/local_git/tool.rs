//! `local_git`: a local coordinator's view and steering of the user's
//! checkout ([`super`]): how it stands, a sync now, and a member's branch
//! checked out for review.
//!
//! Only a channel's coordinator gets it, and only for its own channel's
//! repo: the caller is looked up by its id, never by an argument.

use super::worker::Job;
use crate::agent_definitions::LOCAL_GIT_TOOL_NAME;
use crate::event_loop::coordinator_view::coordinated_channel;
use crate::event_loop::HubLink;
use async_trait::async_trait;
use aura_core_types::{AgentId, ToolDefinition, ToolResult};
use aura_exec_tools::{Tool, ToolContext, ToolError};
use serde::Deserialize;
use serde_json::json;

/// The tool's definition, which a coordinator's turns offer.
#[must_use]
pub(crate) fn definition() -> ToolDefinition {
    ToolDefinition::new(
        LOCAL_GIT_TOOL_NAME,
        "The local git agent, which keeps the user's own checkout in step with what lands \
         (only when you run on the user's computer). `status`: whether local main is in sync, \
         behind or blocked, and why. `sync`: fetch and fast-forward local main now. \
         `checkout` with `branch`: check a member's branch out in the user's checkout for \
         review; `checkout` with `main` takes it back. It never discards or overwrites local \
         work and never pushes: when that would be needed it refuses and says why.",
        json!({
            "type": "object",
            "properties": {
                "action": {"type": "string", "enum": ["status", "sync", "checkout"]},
                "branch": {"type": "string", "description": "The branch to check out (checkout only), such as a member's `aura/...` branch, or `main`."}
            },
            "required": ["action"]
        }),
    )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Status,
    Sync,
    Checkout,
}

#[derive(Debug, Deserialize)]
struct Args {
    action: Action,
    #[serde(default)]
    branch: Option<String>,
}

/// `local_git`.
pub struct LocalGitTool {
    link: HubLink,
}

impl LocalGitTool {
    #[must_use]
    pub fn new(link: HubLink) -> Self {
        Self { link }
    }

    /// The coordinator calling, or why it may not.
    async fn caller(
        &self,
        ctx: &ToolContext,
    ) -> Result<(AgentId, std::sync::Arc<crate::event_loop::AgentHub>), String> {
        let refused = || {
            "local_git: only a channel's coordinator steers its channel's local checkout"
                .to_string()
        };
        let (Some(caller), Some(hub)) = (ctx.caller_agent_id, self.link.hub()) else {
            return Err(refused());
        };
        coordinated_channel(&hub, caller)
            .await
            .ok_or_else(refused)?;
        Ok((caller, hub))
    }
}

#[async_trait]
impl Tool for LocalGitTool {
    fn name(&self) -> &str {
        LOCAL_GIT_TOOL_NAME
    }

    fn definition(&self) -> ToolDefinition {
        definition()
    }

    async fn execute(
        &self,
        ctx: &ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        let args: Args = serde_json::from_value(args)
            .map_err(|e| ToolError::InvalidArguments(format!("local_git: {e}")))?;
        let (caller, hub) = match self.caller(ctx).await {
            Ok(found) => found,
            Err(why) => return Ok(ToolResult::failure(LOCAL_GIT_TOOL_NAME, why)),
        };
        let desk = &hub.coordinated.local_git;
        let answer = match args.action {
            Action::Status => desk.state_of(caller).map(|state| state.to_json()),
            Action::Sync => desk
                .ask(caller, Job::Sync)
                .await
                .map(|state| state.to_json()),
            Action::Checkout => {
                let Some(branch) = args.branch.filter(|branch| !branch.trim().is_empty()) else {
                    return Err(ToolError::InvalidArguments(
                        "local_git: checkout needs a `branch`".to_string(),
                    ));
                };
                let branch = branch.trim().to_string();
                desk.ask(caller, |reply| Job::Checkout(branch, reply))
                    .await
                    .map(|said| json!({"done": said}))
            }
        };
        Ok(match answer {
            Ok(value) => ToolResult::success(LOCAL_GIT_TOOL_NAME, value.to_string()),
            Err(why) => ToolResult::failure(LOCAL_GIT_TOOL_NAME, format!("local_git: {why}")),
        })
    }
}
