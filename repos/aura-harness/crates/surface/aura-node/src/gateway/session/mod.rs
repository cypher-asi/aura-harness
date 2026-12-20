//! WebSocket session state and lifecycle.
//!
//! Each WebSocket connection maps to a `Session` that maintains conversation
//! state, tool configuration, and token accounting across turns.
//!
//! ## Layout
//!
//! - [`state`] — the `Session` struct, its `new` /
//!   `apply_chat_runtime_request` lifecycle, the wire→core permission +
//!   intent-classifier conversions. Split out in Wave 6 / T3 so this file can
//!   stay a thin facade.
//! - [`generation`] — SSE proxy for generation (images / 3D).
//! - [`helpers`] — turn execution helpers shared by the WebSocket path.
//! - [`partial_json`] — partial-JSON repair used during streaming.
//! - [`ws_handler`] — top-level WebSocket handler and turn orchestration.
//! - [`tests`] — unit tests extracted alongside the state split.

mod agent_inbox;
mod chat;
pub(crate) mod chat_run;
mod child_kernel;
mod council;
pub(crate) mod cross_agent_hook;
mod generation;
mod helpers;
mod partial_json;
mod skills;
mod state;
mod subagent_stream;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod continuity_tests;
#[cfg(test)]
mod execution_profile_tests;
mod tool_approval;
mod tool_policy;

pub(crate) use chat::received_uploads;
pub(crate) use chat_run::{busy_run_of, handle_chat_ws_attach, spawn_chat_run};
pub(crate) use council::start_council_run;
pub(crate) use helpers::{prepare_chat_session, ChatRequestError};
pub(crate) use state::agent_permissions_from_wire;
pub use state::Session;
pub(crate) use tool_approval::ToolApprovalBroker;

use aura_context_skills::SkillManager;
use aura_engine::scheduler::Scheduler;
use aura_exec_tools::automaton_tools::AutomatonController;
use aura_exec_tools::domain_tools::DomainApi;
use aura_exec_tools::{ToolCatalog, ToolConfig};
use aura_model::ModelProvider;
use aura_store_db::Store;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

// ============================================================================
// WebSocket Handler Context
// ============================================================================

/// Configuration passed to the WebSocket handler from the router state.
#[derive(Clone)]
pub(crate) struct WsContext {
    /// Default workspace base path.
    pub(crate) workspace_base: PathBuf,
    /// Shared model provider (type-erased).
    pub(crate) provider: Arc<dyn ModelProvider + Send + Sync>,
    /// Persistent store for kernel recording.
    ///
    /// TODO(phase2-followup): Invariant §10 wants this bound to
    /// `Arc<dyn ReadStore>`. The session itself never calls
    /// `append_entry_*`, but it hands the store to `Kernel::new`,
    /// which currently takes `Arc<dyn Store>`. Resolving this
    /// requires splitting the kernel constructor's store argument or
    /// introducing a `WriteHook` seam so the session can bind to the
    /// narrower read surface.
    pub(crate) store: Arc<dyn Store>,
    /// Local scheduler used for foreground subagent dispatch.
    pub(crate) scheduler: Arc<Scheduler>,
    /// Tool configuration (fs/cmd permissions).
    pub(crate) tool_config: ToolConfig,
    /// JWT auth token from the WebSocket upgrade request.
    pub(crate) auth_token: Option<String>,
    /// Canonical tool catalog (shared across sessions).
    pub(crate) catalog: Arc<ToolCatalog>,
    /// Domain API for native spec/task/project/network tool execution.
    pub(crate) domain_api: Option<Arc<dyn DomainApi>>,
    /// Automaton controller for dev-loop lifecycle (None when domain API unavailable).
    pub(crate) automaton_controller: Option<Arc<dyn AutomatonController>>,
    /// Optional project base for remapping project paths (from `AURA_PROJECT_BASE`).
    pub(crate) project_base: Option<PathBuf>,
    /// Optional memory manager for prompt injection and result ingestion.
    pub(crate) memory_manager: Option<Arc<aura_context_memory::MemoryManager>>,
    /// Optional skill manager for per-agent skill injection into prompts.
    pub(crate) skill_manager: Option<Arc<RwLock<SkillManager>>>,
    /// Router URL for generation proxying (from `AURA_GATEWAY_URL`).
    pub(crate) router_url: Option<String>,
    /// aura-os-server base URL used by cross-agent callbacks.
    pub(crate) aura_os_server_url: Option<String>,
    /// Live chat-run registry, shared with [`crate::gateway::RouterState`].
    ///
    /// Threaded into the session so the subagent observability hook can
    /// register a child run keyed by a minted `child_run_id` that
    /// `WS /stream/:child_run_id` can attach to (see
    /// [`chat_run::ChatRunRegistry`]).
    pub(crate) chat_runs: chat_run::ChatRunRegistry,
    /// Run id of the top-level chat run this context drives, set by
    /// [`chat_run::spawn_chat_run`] once the run is registered. Read by
    /// the per-turn kernel build to stamp `parent_run_id` onto each
    /// child subagent run's linkage. `None` outside a live run (the
    /// session bootstrap + test fixtures).
    pub(crate) run_id: Option<String>,
    /// Node-wide agent host; sessions register as root agents.
    pub(crate) agent_host: aura_engine::AgentHost,
    /// Session checkpoints on a cloud node, where a run continues the
    /// agent's conversation (see [`helpers::prepare_chat_session`]).
    /// `None` elsewhere: those callers send the conversation.
    pub(crate) sessions: Option<aura_agent::checkpoint::Checkpoints>,
    /// The cloud node, which traces each agent's conversation as one run
    /// across runs; `None` on other nodes.
    pub(crate) cloud: Option<Arc<crate::cloud_node::CloudNode>>,
    /// The node's preview links, which the preview tools publish; `None`
    /// off the cloud.
    pub(crate) previews: Option<Arc<crate::preview::NodePreviews>>,
    /// Where the hub tools of a cloud agent's run send their calls
    /// ([`crate::hub_tools`]); `None` off the cloud, where the request's
    /// hub tools are ignored.
    pub(crate) hub_calls: Option<Arc<crate::hub_tools::HubCalls>>,
}

impl WsContext {
    /// Build a [`WsContext`] from a [`crate::gateway::RouterState`]
    /// snapshot plus the auth token resolved at the
    /// [`crate::gateway::RouterState`] entry point.
    pub(crate) fn from_state(
        state: &crate::gateway::RouterState,
        auth_token: Option<String>,
    ) -> Self {
        let mut tool_config = state.tool_config.clone();
        // A cloud agent pushes its own branch only.
        if let Some(branch) = state.cloud.git_branch() {
            tool_config.push_branch = Some(branch);
        }
        // Its commits credit whom the hub said: the machine can't look
        // up the user itself.
        tool_config.commit_credit = state.cloud.git_credit();
        Self {
            workspace_base: state.config.workspaces_path(),
            provider: state.provider.clone(),
            store: state.store.clone(),
            scheduler: state.scheduler.clone(),
            tool_config,
            auth_token,
            catalog: state.catalog.clone(),
            domain_api: state.domain_api.clone(),
            automaton_controller: state.automaton_controller.clone(),
            project_base: state.config.project_base.clone(),
            memory_manager: state.memory_manager.clone(),
            skill_manager: state.skill_manager.clone(),
            router_url: state.router_url.clone(),
            aura_os_server_url: state.config.aura_os_server_url.clone(),
            chat_runs: state.chat_runs.clone(),
            run_id: None,
            agent_host: state.agent_host.clone(),
            sessions: state.cloud.sessions().cloned(),
            cloud: state.cloud.enabled().then(|| Arc::clone(&state.cloud)),
            previews: state
                .cloud
                .enabled()
                .then(|| Arc::clone(&state.mesh.previews)),
            hub_calls: state.cloud.enabled().then(|| Arc::clone(&state.mesh.calls)),
        }
    }

    /// Credit the run's commits as its request says (`credit`), on a
    /// cloud node: the hub sends it with every turn, and a managed
    /// machine's claim carries none. Other nodes keep their own, whoever
    /// asks.
    pub(crate) fn with_run_credit(
        mut self,
        credit: Option<aura_core_types::commit_credit::CommitCredit>,
    ) -> Self {
        if self.cloud.is_some() {
            if let Some(credit) = credit.filter(|credit| !credit.is_empty()) {
                self.tool_config.commit_credit = Some(credit);
            }
        }
        self
    }
}
