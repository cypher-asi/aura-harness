//! `post_to_channel`: a member's own post in its channel's chat, for a
//! blocker, a decision, something only the user can do, or a finding.
//! A member on this computer calls it through its kernel
//! ([`PostToChannelTool`]); one on a cloud machine through its hub, as
//! the app's own hub tool ([`ChannelHubTools`]).

use super::post::{may_post, post_now};
use super::{screen, PostKind, Refusal, MAX_CHARS};
use crate::event_loop::inbox::{member_channel, reach_of, HubLink};
use crate::event_loop::model_tools;
use crate::event_loop::subagents::{lock, AgentHub};
use async_trait::async_trait;
use aura_core_protocol::cloud::HubTool;
use aura_core_types::{AgentId, ToolDefinition, ToolResult};
use aura_engine_cloud::github::RepoRef;
use aura_engine_cloud::hub::{assets, CloudHub, HubIntegrations};
use aura_exec_tools::{Tool, ToolContext, ToolError};
use serde::Deserialize;
use serde_json::{json, Value};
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

const PRIVATE_ASSETS: &str = "private_assets";

fn private_assets_tool() -> HubTool {
    HubTool {
        name: PRIVATE_ASSETS.into(),
        description: "Stage exact Git-ignored workspace files for another reachable cloud member \
            of your channel (128 files, 12 KiB total UTF-8 paths, 32 GiB). Staged is NOT delivered. \
            Give the recipient the bundle_id. Only that recipient can inspect the staged manifest \
            or restore to the same paths on its current machine. Retry the same call after \
            interruption; explicitly restore again after moving. Only a successful restore \
            reports verified destination files."
            .into(),
        input_schema: json!({
            "type": "object", "additionalProperties": false,
            "properties": {
                "action": {"type": "string", "enum": ["stage", "inspect", "restore"]},
                "target": {"type": "string", "description": "Stage only: recipient member's full hex agent ID"},
                "paths": {
                    "type": "array", "description": "Stage only: exact workspace-relative paths",
                    "minItems": 1, "maxItems": 128, "uniqueItems": true,
                    "items": {"type": "string", "minLength": 1}
                },
                "bundle_id": {"type": "string", "description": "Required for inspect and restore"}
            },
            "required": ["action"]
        }),
        read_only: false,
        timeout_ms: 3_600_000,
        node_transfer: None,
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum AssetAction {
    Stage { target: String, paths: Vec<String> },
    Inspect { bundle_id: String },
    Restore { bundle_id: String },
}

fn active(hub: &AgentHub, member: AgentId) -> bool {
    lock(&hub.registry)
        .find(member)
        .is_some_and(|agent| !agent.archived && !agent.removed)
}

// Inbox reach can include project peers outside the channel. Require both.
async fn recipient(hub: &Arc<AgentHub>, caller: AgentId, target: &str) -> Result<AgentId, String> {
    let target = AgentId::from_hex(target).map_err(|_| "expected a target member ID")?;
    if caller != target
        && reach_of(hub, caller)
            .await
            .is_some_and(|peers| peers.iter().any(|peer| peer.agent_id == target))
        && active(hub, target)
        && may_post(hub, target)
        && member_channel(hub, caller).is_some_and(|team| member_channel(hub, target) == Some(team))
    {
        return Ok(target);
    }
    Err("target must be another reachable member of your channel".into())
}

impl ChannelHubTools {
    // `caller` comes only from the mesh link, never the arguments.
    async fn private_assets(
        &self,
        hub: &Arc<AgentHub>,
        caller: AgentId,
        args: Value,
    ) -> Result<Value, String> {
        let action: AssetAction = serde_json::from_value(args).map_err(|_| {
            "expected only action and target + paths (stage) or bundle_id (inspect/restore)"
        })?;
        let cloud = self.cloud.upgrade().ok_or("the cloud hub is unavailable")?;
        if !may_post(hub, caller) || !active(hub, caller) || cloud.placed_agent(caller).is_none() {
            return Err("only an active cloud channel member may use private_assets".into());
        }
        let dir = lock(&hub.registry).data_dir().to_path_buf();
        match action {
            AssetAction::Stage { target, paths } => {
                let target = recipient(hub, caller, &target).await?;
                if cloud.placed_agent(target).is_none() {
                    return Err("target must be a cloud member".into());
                }
                let id = assets::stage(&cloud, &dir, caller, target, paths).await?;
                Ok(json!({
                    "status": "staged", "delivered": false,
                    "bundle_id": id, "recipient": target.to_hex()
                }))
            }
            AssetAction::Inspect { bundle_id } => {
                let manifest = assets::inspect(&dir, caller, &bundle_id).await?;
                Ok(json!({
                    "status": "inspect", "bundle_id": bundle_id,
                    "staged_manifest": manifest, "destination_verified": false
                }))
            }
            AssetAction::Restore { bundle_id } => {
                let files = assets::restore(&cloud, &dir, caller, &bundle_id).await?;
                Ok(json!({
                    "status": "restored", "bundle_id": bundle_id,
                    "destination_verified": true, "files": files
                }))
            }
        }
    }
}

#[async_trait]
impl HubIntegrations for ChannelHubTools {
    /// The model picker's, mode and media tools for every agent placed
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
            if crate::event_loop::modes::self_switch::switches_own_mode(&hub, agent) {
                tools.extend(crate::event_loop::mode_tools::hub_tools());
            }
            tools.extend(crate::event_loop::uploads::media::hub_tools(&hub));
        }
        tools.extend(note_hub_tools(&hub, agent));
        if may_post(&hub, agent) {
            tools.push(hub_tool());
            if placed.is_some() && active(&hub, agent) {
                tools.push(private_assets_tool());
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
        if crate::event_loop::mode_tools::is_mode_tool(tool) {
            return crate::event_loop::mode_tools::call_for_hub(&hub, member, tool, &args).await;
        }
        if aura_exec_tools::notes::is_note_tool(tool) {
            return note_call(&hub, member, tool, args).await;
        }
        if tool == PRIVATE_ASSETS {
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

#[cfg(test)]
mod private_assets_tests;
