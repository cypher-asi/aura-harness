//! `post_to_channel`: a member's own post in its channel's chat, for a
//! blocker, a decision, something only the user can do, or a finding.
//! A member on this computer calls it through its kernel
//! ([`PostToChannelTool`]); one on a cloud machine through its hub, as
//! the app's own hub tool ([`ChannelHubTools`]).

use super::post::{may_post, post_now};
use super::{screen, PostKind, Refusal, MAX_CHARS};
use crate::event_loop::inbox::HubLink;
use crate::event_loop::subagents::AgentHub;
use async_trait::async_trait;
use aura_core_protocol::cloud::HubTool;
use aura_core_types::{AgentId, ToolDefinition, ToolResult};
use aura_engine_cloud::hub::HubIntegrations;
use aura_exec_tools::{Tool, ToolContext, ToolError};
use serde::Deserialize;
use std::sync::{Arc, Weak};
use tracing::info;

/// The tool's name.
pub(crate) const POST_TO_CHANNEL_TOOL_NAME: &str = "post_to_channel";

/// How long a cloud call of it may take, in milliseconds.
const CLOUD_TIMEOUT_MS: u64 = 15_000;

const DESCRIPTION: &str = "Post one short message in your channel's chat, under your name, for \
the user and the team: a blocker, a decision you made, something only the user can do \
(needs_user), or a finding that changes the plan or was unexpected. One or two plain sentences, \
at most 300 characters, once per event. Never progress, status, tool output or logs. Your task's \
result and your merge queue outcomes are posted for you: don't post them.";

#[derive(Debug, Deserialize)]
struct PostArgs {
    kind: String,
    text: String,
}

/// The tool's definition.
pub(crate) fn definition() -> ToolDefinition {
    let kinds: Vec<&str> = PostKind::ALL.iter().map(|kind| kind.word()).collect();
    ToolDefinition::new(
        POST_TO_CHANNEL_TOOL_NAME,
        DESCRIPTION,
        serde_json::json!({
            "type": "object",
            "properties": {
                "kind": {"type": "string", "enum": kinds, "description": "What it is."},
                "text": {
                    "type": "string",
                    "maxLength": MAX_CHARS,
                    "description": "One or two plain sentences, like a teammate in Slack."
                }
            },
            "required": ["kind", "text"]
        }),
    )
}

/// Add `post_to_channel` to `tools`, the tools of a turn of `agent`,
/// when it posts in a channel ([`may_post`]), whatever its permanent
/// agent's `tools:` list says.
pub(crate) fn offer_tool(hub: &AgentHub, agent: AgentId, tools: &mut Vec<ToolDefinition>) {
    if may_post(hub, agent) && !tools.iter().any(|t| t.name == POST_TO_CHANNEL_TOOL_NAME) {
        tools.push(definition());
    }
}

/// Post `args` as `member`'s message. Returns what the member is told:
/// what was posted, or why nothing was.
async fn post_for(hub: &Arc<AgentHub>, member: AgentId, args: PostArgs) -> Result<String, String> {
    let Some(kind) = PostKind::parse(&args.kind) else {
        return Err(format!(
            "{POST_TO_CHANNEL_TOOL_NAME}: kind is one of blocker, decision, needs_user, finding"
        ));
    };
    let refused = |why: &str| format!("{POST_TO_CHANNEL_TOOL_NAME}: not posted: {why}");
    let member_may = {
        let hub = Arc::clone(hub);
        tokio::task::spawn_blocking(move || may_post(&hub, member))
            .await
            .unwrap_or(false)
    };
    if !member_may {
        return Err(refused(
            "only a channel's members post with it; a coordinator writes in its own chat and a \
             lead reports to its boss",
        ));
    }
    let text = screen(&args.text).map_err(|refusal| refused(refusal.why()))?;
    if !hub.channel_chat.surfaced.claim(member, &text) {
        return Err(refused(Refusal::Repeat.why()));
    }
    if !post_now(hub, member, text.clone()).await {
        return Err(refused("the channel couldn't store it"));
    }
    info!(member = %member.to_hex(), kind = kind.word(), "A member posted in its channel");
    Ok(format!("Posted in the channel under your name: \"{text}\""))
}

/// `post_to_channel` for the agents running on this computer.
pub struct PostToChannelTool {
    link: HubLink,
}

impl PostToChannelTool {
    #[must_use]
    pub fn new(link: HubLink) -> Self {
        Self { link }
    }
}

#[async_trait]
impl Tool for PostToChannelTool {
    fn name(&self) -> &str {
        POST_TO_CHANNEL_TOOL_NAME
    }

    fn definition(&self) -> ToolDefinition {
        definition()
    }

    async fn execute(
        &self,
        ctx: &ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        let args: PostArgs = serde_json::from_value(args).map_err(|e| {
            ToolError::InvalidArguments(format!("{POST_TO_CHANNEL_TOOL_NAME}: {e}"))
        })?;
        let (Some(member), Some(hub)) = (ctx.caller_agent_id, self.link.hub()) else {
            let why = format!("{POST_TO_CHANNEL_TOOL_NAME}: only a channel's members post with it");
            return Ok(ToolResult::failure(POST_TO_CHANNEL_TOOL_NAME, why));
        };
        Ok(match post_for(&hub, member, args).await {
            Ok(said) => ToolResult::success(POST_TO_CHANNEL_TOOL_NAME, said),
            Err(why) => ToolResult::failure(POST_TO_CHANNEL_TOOL_NAME, why),
        })
    }
}

/// The app's own tools for cloud agents, which the hub runs here: a
/// member's `post_to_channel`.
pub(crate) struct ChannelHubTools(Weak<AgentHub>);

impl ChannelHubTools {
    pub(crate) fn new(hub: &Arc<AgentHub>) -> Self {
        Self(Arc::downgrade(hub))
    }
}

/// `post_to_channel` as a hub tool: read-only for the mode gate, as it
/// changes no file.
fn hub_tool() -> HubTool {
    let definition = definition();
    HubTool {
        name: definition.name,
        description: definition.description,
        input_schema: definition.input_schema,
        read_only: true,
        timeout_ms: CLOUD_TIMEOUT_MS,
        node_transfer: None,
    }
}

#[async_trait]
impl HubIntegrations for ChannelHubTools {
    fn tools_for(&self, agent: &str) -> Vec<HubTool> {
        let (Some(hub), Ok(agent)) = (self.0.upgrade(), AgentId::from_hex(agent)) else {
            return Vec::new();
        };
        if may_post(&hub, agent) {
            vec![hub_tool()]
        } else {
            Vec::new()
        }
    }

    async fn call(
        &self,
        agent: &str,
        tool: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        if tool != POST_TO_CHANNEL_TOOL_NAME {
            return Err(format!("the app runs no tool {tool} for cloud agents"));
        }
        let hub = self.0.upgrade().ok_or("the app is shutting down")?;
        let member = AgentId::from_hex(agent).map_err(|e| format!("agent {agent}: {e}"))?;
        let args: PostArgs = serde_json::from_value(args)
            .map_err(|e| format!("{POST_TO_CHANNEL_TOOL_NAME}: {e}"))?;
        let said = post_for(&hub, member, args).await?;
        Ok(serde_json::json!({ "posted": said }))
    }
}
