//! `post_to_channel`: a member's own post in its channel's chat, for a
//! blocker, a decision, something only the user can do, or a finding.
//! A member on this computer calls it through its kernel
//! ([`PostToChannelTool`]); one on a cloud machine through its hub, as
//! the app's own hub tool ([`ChannelHubTools`]).

mod private_assets;

use super::post::{may_post, post_now};
use super::{screen, PostKind, Refusal, MAX_CHARS};
use crate::event_loop::inbox::HubLink;
use crate::event_loop::model_tools;
use crate::event_loop::subagents::AgentHub;
use async_trait::async_trait;
use aura_core_protocol::cloud::HubTool;
use aura_core_types::{AgentId, ToolDefinition, ToolResult};
use aura_engine_cloud::github::RepoRef;
use aura_engine_cloud::hub::{CloudHub, HubIntegrations};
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

/// Channel tools whose calls arrive over a placed agent's authenticated link.
/// Both references are weak: the cloud hub owns this dispatcher.
pub(crate) struct ChannelHubTools {
    agents: Weak<AgentHub>,
    cloud: Weak<CloudHub>,
}

/// A cloud sidekick's note tools: its chat's, as a local one gets them.
fn note_hub_tools(hub: &AgentHub, agent: AgentId) -> Vec<HubTool> {
    let Some(ties) = hub.notes.as_ref().map(crate::notes::NotesHandle::ties) else {
        return Vec::new();
    };
    if ties.note_of(agent).is_none() {
        return Vec::new();
    }
    aura_exec_tools::notes::note_tool_definitions(ties.may_edit(agent))
        .into_iter()
        .map(|definition| HubTool {
            read_only: definition.name != aura_exec_tools::notes::EDIT_NOTE_TOOL_NAME,
            name: definition.name,
            description: definition.description,
            input_schema: definition.input_schema,
            timeout_ms: CLOUD_TIMEOUT_MS * 4,
            node_transfer: None,
        })
        .collect()
}

/// A cloud sidekick's note tool call, run here against the user's notes.
async fn note_call(
    hub: &AgentHub,
    agent: AgentId,
    tool: &str,
    args: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let notes = hub
        .notes
        .clone()
        .ok_or("Notes isn't running in this session")?;
    let tool = tool.to_owned();
    let text = tokio::task::spawn_blocking(move || {
        aura_exec_tools::notes::call(&notes, agent, &tool, &args)
    })
    .await
    .map_err(|e| format!("the note tool stopped: {e}"))??;
    Ok(serde_json::json!({ "text": text }))
}

impl ChannelHubTools {
    pub(crate) fn new(hub: &Arc<AgentHub>, cloud: Weak<CloudHub>) -> Self {
        Self {
            agents: Arc::downgrade(hub),
            cloud,
        }
    }
}

const REFRESH: &str = "refresh_repository";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RefreshArgs {
    candidate: String,
    #[serde(default)]
    repository_id: Option<u64>,
}

fn refresh_tool() -> HubTool {
    HubTool {
        name: REFRESH.into(),
        description: "Point your project's GitHub repository at its new name after a rename \
            on GitHub. Checkpoints and the merge queue use the new name from then on; your \
            branch, commits and queued entries stay as they are. GitHub must confirm the \
            repository: the new name must be the one your project's old name now leads to. \
            The repository ID is recorded from what GitHub reports; give it only to check it."
            .into(),
        input_schema: serde_json::json!({
            "type": "object", "additionalProperties": false,
            "properties": {
                "candidate": {"type": "string", "description": "The repository's GitHub owner/name now"},
                "repository_id": {"type": "integer", "minimum": 1,
                    "description": "Optional: the numeric GitHub repository ID you expect; refused if GitHub reports another"}
            },
            "required": ["candidate"]
        }),
        read_only: false,
        timeout_ms: 180_000,
        node_transfer: None,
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

impl ChannelHubTools {
    /// `refresh_repository` for `member`, a channel member placed with a
    /// repository.
    async fn refresh(
        &self,
        hub: &AgentHub,
        member: AgentId,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        if !may_post(hub, member) {
            return Err("only a channel member can refresh its repository".into());
        }
        if !args.is_object() {
            return Err("expected an object containing a candidate repository".into());
        }
        let args: RefreshArgs = serde_json::from_value(args)
            .map_err(|_| "expected only a candidate repository".to_string())?;
        let candidate = RepoRef::from_full_name(&args.candidate)
            .ok_or_else(|| "expected a GitHub owner/name".to_string())?;
        let cloud = self.cloud.upgrade().ok_or("the cloud hub is unavailable")?;
        let binding = cloud
            .refresh_repository(member, &candidate, args.repository_id)
            .await
            .map_err(|e| e.to_string())?;
        Ok(serde_json::json!({
            "canonical": binding.canonical.full_name(),
            "repository_id": binding.id,
        }))
    }
}

#[async_trait]
impl HubIntegrations for ChannelHubTools {
    /// The model picker's and the media tools for every agent placed
    /// here, whose turns this app dispatches; a channel member's post
    /// besides, and its repository refresh when it has a repository.
    fn tools_for(&self, agent: &str) -> Vec<HubTool> {
        let (Some(hub), Ok(agent)) = (self.agents.upgrade(), AgentId::from_hex(agent)) else {
            return Vec::new();
        };
        let placed = self
            .cloud
            .upgrade()
            .and_then(|cloud| cloud.placed_agent(agent));
        let mut tools = Vec::new();
        if placed.is_some() {
            tools.extend(model_tools::hub_tools());
            tools.extend(crate::event_loop::uploads::media::hub_tools(&hub));
        }
        tools.extend(note_hub_tools(&hub, agent));
        if may_post(&hub, agent) {
            tools.push(hub_tool());
            if placed.is_some() && private_assets::active(&hub, agent) {
                tools.push(private_assets::definition());
            }
            if placed.and_then(|p| p.repo).is_some() {
                tools.push(refresh_tool());
            }
        }
        tools
    }

    async fn call(
        &self,
        agent: &str,
        tool: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let hub = self.agents.upgrade().ok_or("the app is shutting down")?;
        let member = AgentId::from_hex(agent).map_err(|e| format!("agent {agent}: {e}"))?;
        if model_tools::is_model_tool(tool) {
            return model_tools::call_for_hub(&hub, member, tool, &args).await;
        }
        if aura_exec_tools::notes::is_note_tool(tool) {
            return note_call(&hub, member, tool, args).await;
        }
        if tool == private_assets::NAME {
            return self.private_assets(&hub, member, args).await;
        }
        if tool == REFRESH {
            return self.refresh(&hub, member, args).await;
        }
        if crate::event_loop::uploads::media::is_media_hub_tool(tool) {
            let cloud = self.cloud.upgrade().ok_or("the app is shutting down")?;
            return crate::event_loop::uploads::media::hub_call(&hub, &cloud, member, tool, args)
                .await;
        }
        if tool != POST_TO_CHANNEL_TOOL_NAME {
            return Err(format!("the app runs no tool {tool} for cloud agents"));
        }
        let args: PostArgs = serde_json::from_value(args)
            .map_err(|e| format!("{POST_TO_CHANNEL_TOOL_NAME}: {e}"))?;
        let said = post_for(&hub, member, args).await?;
        Ok(serde_json::json!({ "posted": said }))
    }
}
