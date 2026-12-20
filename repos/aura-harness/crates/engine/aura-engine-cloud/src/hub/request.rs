//! The chat run a cloud agent's turn asks its node for, and the policy
//! its node holds the turn to.

use crate::machine_env::WORKSPACE_DIR;
use aura_core_protocol::{
    AgentCapabilities, AgentIdentity, AgentPermissionsWire, AgentToolPermissionsWire,
    ModelSelection, RuntimeRequest, RuntimeRequestType, ToolStateWire, WorkspaceLocation,
};
use aura_core_types::AgentId;

/// What one turn of a cloud agent asks its node for.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct TurnAsk {
    /// Recover the existing turn after a restart, if the node still has
    /// one. The recovery prompt is sent only when no turn survived.
    pub resume_existing: bool,
    /// What the agent is asked.
    pub prompt: String,
    /// The model to run. Callers set it: a node has no default model for
    /// chat runs, and a turn without one fails there with "model name
    /// must not be empty" (aura-app resolves Gate to a concrete pick).
    pub model: Option<String>,
    /// The model that titles the chat from the prompt, when it wants a
    /// title.
    pub title_model: Option<String>,
    /// For a managed VM, only a short-lived Gateway grant, never a ZID session.
    pub auth_jwt: Option<String>,
    /// The model authorization revision, not the machine generation.
    pub managed_revision: Option<u64>,
    /// Where the agent's `claude/*` calls go once the plan's limit is
    /// reached (`zos` or `off`); `None` leaves it to the node.
    pub plan_limit_fallback: Option<String>,
    /// What the agent's turns add to the node's prompt, as they would
    /// here: its project's instructions, its permanent agent, plan mode,
    /// its channel. `None` leaves the node's prompt as it is.
    pub system_prompt: Option<String>,
    /// Tools the node offers that the agent may not call, as its
    /// permanent agent leaves them out.
    pub tools_off: Vec<String>,
    /// The agent's skills, sent to its node before the turn when they
    /// changed; `system_prompt` then carries none of their text.
    pub skills: Option<TurnSkills>,
    /// What the prompt carries for the node, attachments included: the
    /// node writes each to the agent's workspace and gives the images to
    /// the model. The hub fills in the files of `uploads` as it sends
    /// them.
    pub attachments: Vec<aura_core_protocol::MessageAttachment>,
    /// The files the user attached, by where the hub keeps them: sent to
    /// the node before the prompt, a part at a time, so a file of any
    /// size goes ([`CloudHub::run_turn`](super::CloudHub::run_turn)).
    pub uploads: Vec<TurnUpload>,
    /// Who the prompt is from, as the harness says: the node records it
    /// with this sender. `None` for a caller that doesn't say.
    pub origin: Option<aura_core_types::PromptOrigin>,
    /// Who gets credit for the commits the turn makes; the hub fills it
    /// in ([`CloudHub::run_turn`](super::CloudHub::run_turn)).
    pub commit_credit: Option<aura_core_types::commit_credit::CommitCredit>,
}

/// A file attached to a turn's prompt: what it is, and where the hub's
/// copy is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnUpload {
    /// The attachment, as the record keeps it
    pub reference: aura_core_types::attachments::AttachmentRef,
    /// The hub's copy of its bytes, in its upload store
    pub path: std::path::PathBuf,
}

impl std::fmt::Debug for TurnAsk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TurnAsk")
            .field("resume_existing", &self.resume_existing)
            .field("model", &self.model)
            .field("authenticated", &self.auth_jwt.is_some())
            .finish_non_exhaustive()
    }
}

/// An agent's skills for its cloud turn ([`CloudHub::run_turn`](super::CloudHub::run_turn)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnSkills {
    /// Their folders, for the node to list them and serve `load_skill`
    pub bundle: aura_core_protocol::cloud::SkillBundle,
    /// The turn's system prompt with every skill's text in it, for a node
    /// that can't take the folders
    pub full_system_prompt: String,
}

impl super::CloudHub {
    /// Fill in what the hub adds to `ask` before `agent`'s turn starts on
    /// `node`: its skills sent ahead, the commit tools an outdated node
    /// can't serve held back, and who its commits are credited to.
    pub(super) async fn complete_ask(
        &self,
        node: &super::node_client::NodeClient,
        agent: AgentId,
        ask: &mut TurnAsk,
    ) {
        let hex = agent.to_hex();
        self.deliver_skills(node, agent, ask).await;
        self.hold_back_commit_tools(&hex, ask).await;
        ask.commit_credit = self.turn_credit(&hex).await;
    }
}

/// The chat run request for `ask`, a turn of `agent`.
pub(super) fn chat_request(agent: AgentId, ask: &TurnAsk) -> RuntimeRequest {
    RuntimeRequest {
        r#type: RuntimeRequestType::Chat {
            conversation_messages: Vec::new(),
        },
        agent_identity: AgentIdentity {
            partition_id: Some(agent.to_hex()),
            system_prompt: ask.system_prompt.as_deref().map(with_workspace),
            ..AgentIdentity::default()
        },
        model: ModelSelection {
            id: ask.model.clone(),
            managed_revision: ask.managed_revision,
            // No step limit: a member's long task runs until it is done,
            // with its context compacted as it fills, as on the hub's
            // own computer. The node's default of `MAX_TURNS` model calls
            // ended cloud members' turns partway through multi-part
            // tasks, after a notice to wrap up at 60% of it.
            max_turns: Some(u32::MAX),
            title_model: ask.title_model.clone(),
            plan_limit_fallback: ask.plan_limit_fallback.clone(),
            ..ModelSelection::default()
        },
        workspace: WorkspaceLocation {
            project_path: Some(WORKSPACE_DIR.to_string()),
            commit_credit: ask.commit_credit.clone(),
            ..WorkspaceLocation::default()
        },
        project: None,
        agent_permissions: cloud_agent_permissions(),
        tool_permissions: tools_off(&ask.tools_off),
        agent_capabilities: AgentCapabilities::default(),
        auth_jwt: ask.auth_jwt.clone(),
        user_id: "hub".to_string(),
        mode: None,
    }
}

/// `prompt` with where the workspace is: a node given a prompt of its
/// own no longer adds that to its own.
fn with_workspace(prompt: &str) -> String {
    format!(
        "{prompt}\n\nYour workspace root is `{WORKSPACE_DIR}`. All relative file paths are \
         resolved against this directory."
    )
}

/// `tools` turned off for the turn; `None` leaves every tool to the
/// node's policy.
fn tools_off(tools: &[String]) -> Option<AgentToolPermissionsWire> {
    (!tools.is_empty()).then(|| AgentToolPermissionsWire {
        per_tool: tools
            .iter()
            .map(|tool| (tool.clone(), ToolStateWire::Off))
            .collect(),
    })
}

/// What a cloud agent may do on its machine. Sent explicitly: an empty
/// bundle means full access on a node, which includes computer use, and
/// a cloud machine has no screen (and OpenRouter refuses the computer
/// tool's server-tool entry).
fn cloud_agent_permissions() -> AgentPermissionsWire {
    use aura_core_protocol::CapabilityWire;
    AgentPermissionsWire {
        capabilities: vec![
            CapabilityWire::SpawnAgent,
            CapabilityWire::ControlAgent,
            CapabilityWire::ReadAgent,
            CapabilityWire::ListAgents,
            CapabilityWire::InvokeProcess,
            CapabilityWire::ReadAllProjects,
            CapabilityWire::WriteAllProjects,
        ],
        ..AgentPermissionsWire::default()
    }
}

/// The policy a cloud agent's node enforces on its turns: the permissions
/// [`chat_request`] sends, over the node's defaults (the `Agent` mode, no
/// per-tool settings), as the node builds it for a chat run. The tools a
/// permanent agent leaves out are off on top of it.
#[must_use]
pub fn cloud_policy() -> aura_agent_kernel::PolicyConfig {
    aura_agent_kernel::PolicyConfig {
        agent_permissions: aura_core_protocol::agent_permissions_from_wire(
            cloud_agent_permissions(),
        ),
        ..aura_agent_kernel::PolicyConfig::default()
    }
    .with_user_default(aura_core_types::UserToolDefaults::default())
    .with_agent_override(None)
    .with_mode(aura_core_types::AgentMode::Agent)
}
