//! Extensible tool trait for trait-based dispatch.
//!
//! Each tool is a struct implementing [`Tool`], providing its name,
//! JSON schema definition, and execution logic. The [`ToolExecutor`](crate::ToolExecutor)
//! dispatches to tools via `HashMap` lookup instead of a hardcoded match.

use crate::error::ToolError;
use crate::sandbox::Sandbox;
use crate::ToolConfig;
use async_trait::async_trait;
use aura_core_types::{
    ActionId, AgentId, AgentMode, AgentPermissions, AgentToolPermissions, Capability, KernelMode,
    ToolDefinition, ToolResult, UserToolDefaults,
};
pub use aura_exec_traits::{
    AgentControlHook, AgentMessage, AgentReadHook, BackgroundJob, BackgroundProcess,
    BackgroundProcessHook, CommandOutputHook, DeliveryMode, FileChangeHook, SubagentDispatchHook,
};
use aura_exec_traits::{RunScratch, SpawnHook};
use std::sync::Arc;

/// Context provided to tools during execution.
pub struct ToolContext {
    /// Sandbox for path validation and resolution.
    pub sandbox: Sandbox,
    /// Tool configuration (limits, permissions).
    pub config: ToolConfig,
    /// Phase 5: agent id of the caller that issued this tool call, when
    /// known. Cross-agent tools read this to populate parent-chain metadata
    /// on the resulting transaction.
    pub caller_agent_id: Option<AgentId>,
    /// Caller's **external** agent id — the upstream OS UUID that the
    /// outer system (aura-os-server) uses to identify this agent on its
    /// REST surface. Distinct from [`Self::caller_agent_id`], which is the
    /// harness's internal `aura_core_types::AgentId` (a 32-byte blake3 hash whose
    /// `Display` impl truncates to 16 hex chars and is irreversible to the
    /// upstream UUID).
    ///
    /// Cross-agent tools (`send_to_agent`, `delegate_task`,
    /// `agent_lifecycle`) ship this value to aura-os-server as
    /// `originating_agent_id` / `parent_agent_id` so the server-side
    /// async-reply callback (`spawn_cross_agent_reply_callback` in
    /// `apps/aura-os-server/src/handlers/agents/chat/cross_agent_reply.rs`)
    /// can POST the recipient's reply back into the originator's session at
    /// `/api/agents/{originating_agent_id}/events/stream`. The route is
    /// declared `Path<AgentId>` where `AgentId` is a `Uuid`, so passing the
    /// truncated harness hash here is a silent 400 — the reply is lost.
    /// Populated by the runtime from `SessionState::skill_agent_id`
    /// (which carries `RuntimeRequest.agent_identity.template_id` when set,
    /// otherwise the raw runtime agent id).
    pub caller_external_agent_id: Option<String>,
    /// Project that owns the caller's active conversation. Cross-agent
    /// delivery forwards this value to aura-os-server so an agent reused
    /// across projects receives the message in the originating project.
    pub caller_project_id: Option<String>,
    /// Phase 5: caller's scope + capability grants. Cross-agent tools (e.g.
    /// `spawn_agent`) enforce strict-subset semantics against this bundle.
    pub caller_permissions: Option<AgentPermissions>,
    /// Caller per-agent tool override, when present for this session.
    pub caller_tool_permissions: Option<AgentToolPermissions>,
    /// User default used with `caller_tool_permissions` for monotonic spawn
    /// checks.
    pub user_tool_defaults: UserToolDefaults,
    /// Phase 5: ancestor chain for the caller (immediate parent first, root
    /// last). Used for cycle prevention in `spawn_agent`.
    pub parent_chain: Vec<AgentId>,
    /// Phase 5: originating end-user id that began this delegate chain.
    /// Propagated onto every Delegate transaction for billing attribution.
    pub originating_user_id: Option<String>,
    /// Phase 5 part 2: optional spawn hook used by the `spawn_agent` tool to
    /// actually persist a new child agent. `None` means "no hook wired" â€” the
    /// tool returns a pure outcome payload without touching a store.
    pub spawn_hook: Option<Arc<dyn SpawnHook>>,
    /// Phase 5 part 2: optional cross-agent control hook used by
    /// `send_to_agent`, `agent_lifecycle`, and `delegate_task` to deliver
    /// effects to the target agent. `None` means the tool fails closed after
    /// the permission gate instead of reporting a fake no-op success.
    pub agent_control_hook: Option<Arc<dyn AgentControlHook>>,
    /// Phase 5 part 2: optional read hook used by `get_agent_state` and
    /// `list_agents` to fetch read-only agent data.
    pub agent_read_hook: Option<Arc<dyn AgentReadHook>>,
    /// Optional runtime dispatch hook for foreground `task` subagents.
    /// `None` means the `task` tool fails closed.
    pub subagent_dispatch: Option<Arc<dyn SubagentDispatchHook>>,
    /// Phase 7b: caller's resolved [`AgentMode`] snapshot. Threaded
    /// to the `task` tool so child derivation can enforce mode
    /// narrowing.
    pub caller_mode: Option<AgentMode>,
    /// Phase 7b: caller's resolved [`KernelMode`] snapshot.
    pub caller_kernel_mode: Option<KernelMode>,
    /// Phase 7b: caller's resolved model identifier snapshot.
    pub caller_model_id: Option<String>,
    /// Model-supplied `tool_use` id of the tool call currently being
    /// executed, when known. Threaded from
    /// [`ExecuteContext::tool_use_id`](aura_exec_traits::ExecuteContext)
    /// so the `task` tool can use the real tool-use block id as the
    /// subagent dispatch `tool_call_id` — this is what the UI binds the
    /// spawned subagent card to (`parent_tool_use_id`). `None` falls
    /// back to any caller-stamped dedupe key on the tool input.
    pub current_tool_use_id: Option<String>,
    /// Kernel action id of the tool call currently being executed.
    pub current_action_id: Option<ActionId>,
    /// Takes over commands `run_command` starts with `background: true`,
    /// and backs the job tools. `None` makes such calls fail.
    pub background_processes: Option<Arc<dyn BackgroundProcessHook>>,
    /// Shown what a foreground `run_command` prints while it runs.
    pub command_output: Option<Arc<dyn CommandOutputHook>>,
    /// Commands may only write inside the workspace (see
    /// [`crate::confine`]), and skip the command allowlists since the
    /// confinement bounds them; set under the `yolo` approval level.
    pub confine_writes: bool,
    /// Tools may reach the whole host filesystem: the sandbox is OS-wide
    /// and commands skip the command allowlists. Set for a local channel
    /// agent at the `yolo` or `xyolo` approval level (see
    /// [`aura_exec_traits::ExecuteContext::host_access`]).
    pub host_access: bool,
    /// The run's private folder for command temp files, caches and builds;
    /// commands get variables naming it and, when confined, write there
    /// instead of the shared temp and cache folders.
    pub run_scratch: Option<RunScratch>,
    /// Where `git_ship` has its pre-ship check run: the repo's merge
    /// runner. `None` runs it on this machine.
    pub preship_hook: Option<Arc<dyn crate::git_tool::PreshipHook>>,
    /// Who publishes the branch `git_ship` ships from a workspace
    /// without `origin`: a cloud machine's hub. `None` queues such a
    /// branch for a local landing.
    pub ship_relay: Option<Arc<dyn crate::git_tool::ShipRelay>>,
}

impl ToolContext {
    /// Construct a minimal context with only the fields required pre-phase-5.
    /// All new cross-agent fields default to `None` / empty.
    #[must_use]
    pub fn new(sandbox: Sandbox, config: ToolConfig) -> Self {
        Self {
            sandbox,
            config,
            caller_agent_id: None,
            caller_external_agent_id: None,
            caller_project_id: None,
            caller_permissions: None,
            caller_tool_permissions: None,
            user_tool_defaults: UserToolDefaults::default(),
            parent_chain: Vec::new(),
            originating_user_id: None,
            spawn_hook: None,
            agent_control_hook: None,
            agent_read_hook: None,
            subagent_dispatch: None,
            caller_mode: None,
            caller_kernel_mode: None,
            caller_model_id: None,
            current_tool_use_id: None,
            current_action_id: None,
            background_processes: None,
            command_output: None,
            confine_writes: false,
            host_access: false,
            run_scratch: None,
            preship_hook: None,
            ship_relay: None,
        }
    }
}

/// Trait for extensible tool implementations.
///
/// The `ToolExecutor` holds a `HashMap<String, Box<dyn Tool>>` and dispatches
/// calls by name lookup. Built-in tools and external tools both implement
/// this trait.
#[async_trait]
pub trait Tool: Send + Sync {
    /// Unique tool name used for dispatch (e.g., "read_file", "run_command").
    fn name(&self) -> &str;

    /// JSON schema definition sent to the model.
    fn definition(&self) -> ToolDefinition;

    /// Execute the tool with parsed arguments.
    async fn execute(
        &self,
        ctx: &ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolResult, ToolError>;

    /// Phase 5: capabilities required on the caller's `AgentPermissions` for
    /// this tool to be visible + callable. Default is empty (tool is
    /// universally visible, matching pre-phase-5 behavior).
    ///
    /// `ToolCatalog::visible_tools` filters the catalog against this set;
    /// the kernel `Policy` layer additionally enforces it at proposal time
    /// via `PolicyConfig::tool_capability_requirements`.
    fn required_capabilities(&self) -> Vec<Capability> {
        Vec::new()
    }

    /// The file a call with `args` writes, renames or deletes, as the model
    /// gave it. Tools that change files return it so the executor can tell
    /// a [`FileChangeHook`] before the change; the default is `None`.
    fn changed_path<'a>(&self, _args: &'a serde_json::Value) -> Option<&'a str> {
        None
    }
}

/// The `path` argument of a file-changing tool call.
pub(crate) fn path_arg(args: &serde_json::Value) -> Option<&str> {
    args.get("path").and_then(serde_json::Value::as_str)
}

/// Returns all built-in tool instances.
pub fn builtin_tools() -> Vec<Box<dyn Tool>> {
    use crate::fs_tools::{
        CmdRunTool, FsDeleteTool, FsEditTool, FsFindTool, FsLsTool, FsReadTool, FsStatTool,
        FsWriteTool, SearchCodeTool,
    };

    vec![
        Box::new(FsLsTool),
        Box::new(FsReadTool),
        Box::new(FsStatTool),
        Box::new(FsWriteTool),
        Box::new(FsEditTool),
        Box::new(FsDeleteTool),
        Box::new(FsFindTool),
        Box::new(SearchCodeTool),
        Box::new(CmdRunTool),
        Box::new(crate::git_tool::GitCommitTool),
        Box::new(crate::git_tool::GitPushTool),
        Box::new(crate::git_tool::GitCommitPushTool),
        Box::new(crate::git_tool::GitShipTool),
        Box::new(crate::git_tool::GitStartTaskTool),
        Box::new(crate::git_tool::GitCheckpointTool),
        Box::new(crate::plan_tools::CreatePlanTool),
        Box::new(crate::todo::TodoWriteTool),
    ]
}
