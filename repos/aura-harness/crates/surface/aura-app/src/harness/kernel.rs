//! The kernel each agent of the hub runs on.

use crate::event_loop;
use crate::file_checkpoints::FileCheckpoints;
use crate::long_run::WebTools;
use aura_agent_kernel::{ExecutorRouter, Kernel, KernelConfig};
use aura_core_types::{AgentId, AgentPermissions};
use aura_exec_tools::git_tool::CheckoutGuard;
use aura_exec_tools::todo::TodoWriteTool;
use aura_exec_tools::{BackgroundProcessHook, SubagentDispatchHook, ToolConfig, ToolExecutor};
use aura_model::ModelProvider;
use aura_ui::UiCommand;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::mpsc;

/// What the kernel factory builds each agent's kernel from.
pub(super) struct KernelParts {
    pub(super) scope: Option<crate::headless::ScopedTools>,
    pub(super) store: Arc<dyn aura_store_db::Store>,
    pub(super) provider: Arc<dyn ModelProvider + Send + Sync>,
    pub(super) config: KernelConfig,
    pub(super) tool_config: ToolConfig,
    pub(super) background: Arc<dyn BackgroundProcessHook>,
    pub(super) files: FileCheckpoints,
    pub(super) commands: mpsc::Sender<UiCommand>,
    pub(super) agents: Option<event_loop::TerminalAgents>,
    pub(super) approvals: Option<Arc<event_loop::TerminalApprovals>>,
    pub(super) web_tools: WebTools,
    /// The hub, once built: agents reach their peers and `assign` through it.
    pub(super) hub: event_loop::HubLink,
    /// This computer's preview links, which the preview tools publish.
    pub(super) previews: Arc<crate::previews::AppPreviews>,
}

impl KernelParts {
    /// The kernel factory reading agents' records with `reads`, else
    /// `store`, whose kernels hand their `task` calls to `dispatcher`.
    pub(super) fn into_factory(
        self,
        store: Arc<aura_store_db::RocksStore>,
        reads: Option<Arc<dyn aura_store_db::ReadStore>>,
        dispatcher: Arc<dyn SubagentDispatchHook>,
    ) -> event_loop::KernelFactory {
        let files = self.files.clone();
        let hub = self.hub.clone();
        let previews = Arc::clone(&self.previews);
        let build = Box::new(move |agent_id, parent_chain, folder| {
            self.kernel(&dispatcher, agent_id, parent_chain, folder)
        });
        let reads = reads.unwrap_or(store as Arc<dyn aura_store_db::ReadStore>);
        event_loop::KernelFactory::new(reads, build)
            .with_file_checkpoints(files)
            .with_hub(hub)
            .with_previews(previews)
    }

    /// Register the tools only the app has: todos, `assign`, `load_skill`
    /// the memory tools, whose changes are kernel records, and the preview
    /// tools.
    fn register_own_tools(&self, executor: &mut ToolExecutor) {
        let keeper: Arc<dyn aura_exec_tools::memory::MemoryKeeper> = Arc::new(
            aura_engine::memory::KernelMemory::new(aura_engine::memory::MemoryWriter::new(
                Arc::clone(&self.store),
                self.config.record_observer.clone(),
            )),
        );
        for tool in aura_exec_tools::memory::memory_tools(&keeper) {
            executor.register(tool);
        }
        let previews: Arc<dyn aura_exec_tools::preview::PreviewKeeper> = self.previews.clone();
        for tool in aura_exec_tools::preview::preview_tools(&previews) {
            executor.register(tool);
        }
        executor.register(Box::new(TodoWriteTool));
        self.register_hub_tools(executor);
        // The Notes sidekick's tools, served by the hub's Notes service.
        let notes: Arc<dyn aura_exec_tools::notes::NoteKeeper> =
            Arc::new(crate::notes::HubNotes::new(self.hub.clone()));
        for tool in aura_exec_tools::notes::note_tools(&notes) {
            executor.register(tool);
        }
    }

    /// Register the tools that act through the hub: channel work, the
    /// queue, members, the model picker and `load_skill`.
    fn register_hub_tools(&self, executor: &mut ToolExecutor) {
        executor.register(Box::new(event_loop::AssignTool::new(self.hub.clone())));
        executor.register(Box::new(event_loop::QueueStatusTool::new(self.hub.clone())));
        executor.register(Box::new(event_loop::ChannelTasksTool::new(
            self.hub.clone(),
        )));
        executor.register(Box::new(event_loop::CloudStatusTool::new(self.hub.clone())));
        executor.register(Box::new(event_loop::CloudReplaceTool::new(
            self.hub.clone(),
        )));
        executor.register(Box::new(event_loop::MemberLogTool::new(self.hub.clone())));
        for kind in event_loop::WorkKind::ALL {
            executor.register(Box::new(event_loop::WorkTool::new(self.hub.clone(), kind)));
        }
        executor.register(Box::new(event_loop::QueueRunnerTool::new(self.hub.clone())));
        executor.register(Box::new(event_loop::QueueLeaseTool::new(self.hub.clone())));
        executor.register(Box::new(event_loop::QueueReleaseLeaseTool::new(
            self.hub.clone(),
        )));
        executor.register(Box::new(event_loop::LocalGitTool::new(self.hub.clone())));
        executor.register(Box::new(event_loop::PostToChannelTool::new(
            self.hub.clone(),
        )));
        executor.register(Box::new(event_loop::PublishMediaTool::new(
            self.hub.clone(),
        )));
        for tool in event_loop::GenerateMediaTool::all(&self.hub) {
            executor.register(Box::new(tool));
        }
        for kind in event_loop::ModelToolKind::ALL {
            executor.register(Box::new(event_loop::ModelPickerTool::new(
                self.hub.clone(),
                kind,
            )));
        }
        executor.register(Box::new(event_loop::ManageMembersTool::new(
            self.hub.clone(),
        )));
        executor.register(Box::new(event_loop::RefreshSignInTool::new(
            self.hub.clone(),
        )));
        for kind in event_loop::ActionKind::ALL {
            executor.register(Box::new(event_loop::QueueActionTool::new(
                self.hub.clone(),
                kind,
            )));
        }
        executor.register(Box::new(aura_exec_tools::skills::LoadSkillTool::new(
            Arc::new(event_loop::DefinitionSkills::new(self.hub.clone())),
        )));
    }

    /// The tool config of `agent_id`: this hub's, with its commit credit
    /// and, for a channel agent, the checkout guard.
    fn tool_config_for(&self, agent_id: AgentId) -> ToolConfig {
        ToolConfig {
            commit_credit: self.commit_credit(agent_id),
            checkout_guard: self.checkout_guard(agent_id),
            ..self.tool_config.clone()
        }
    }

    /// The guard of a channel agent's git tools, coordinators and
    /// subagents included: never commit, push or branch in the user's
    /// own checkouts (the repositories of every project folder), nor
    /// commit on the queue's target. `None` for an agent in no channel.
    fn checkout_guard(&self, agent_id: AgentId) -> Option<CheckoutGuard> {
        let hub = self.hub.hub()?;
        if !hub.channel_members.lock().ok()?.contains(&agent_id) {
            return None;
        }
        let folders: Vec<PathBuf> = {
            let registry = hub.registry.lock().ok()?;
            registry
                .projects()
                .iter()
                .map(|project| project.folder.clone())
                .collect()
        };
        let shared =
            crate::isolation::member::shared_checkouts(folders.iter().map(PathBuf::as_path));
        Some(CheckoutGuard { shared })
    }

    /// Who `agent_id`'s commits credit: it and the user
    /// ([`crate::integrations::Integrations::local_credit`]).
    fn commit_credit(
        &self,
        agent_id: AgentId,
    ) -> Option<aura_core_types::commit_credit::CommitCredit> {
        let integrations = crate::integrations::get()?;
        let code = self.hub.hub().and_then(|hub| {
            let registry = hub.registry.lock().ok()?;
            registry.find(agent_id).and_then(|found| found.code.clone())
        });
        integrations.local_credit(code.as_deref())
    }

    /// Whether `agent_id`, spawned by `parent_chain`, acts in a channel
    /// on this machine: it or an agent above it is a channel member
    /// (including subagents). Except for coordinators, such an agent works for
    /// the user on the user's own computer, so at `yolo` it gets the
    /// user's full filesystem access (`KernelConfig::host_access_at_yolo`).
    fn acts_in_channel(&self, agent_id: AgentId, parent_chain: &[AgentId]) -> bool {
        let Some(hub) = self.hub.hub() else {
            return false;
        };
        let Ok(members) = hub.channel_members.lock() else {
            return false;
        };
        acts_in_channel(&members, agent_id, parent_chain)
    }

    /// The kernel for `agent_id`, spawned by `parent_chain` (nearest
    /// first), with its tools run in `folder` (`None`: the launch folder).
    fn kernel(
        &self,
        dispatcher: &Arc<dyn SubagentDispatchHook>,
        agent_id: AgentId,
        parent_chain: Vec<AgentId>,
        folder: Option<PathBuf>,
    ) -> anyhow::Result<Kernel> {
        let mut config = self.config.clone();
        // A scoped (headless XYOLO) session keeps its narrow sandbox.
        config.host_access_at_yolo =
            self.scope.is_none() && self.acts_in_channel(agent_id, &parent_chain);
        let mut executor = match &self.scope {
            Some(scope) => {
                let workspace = folder
                    .as_deref()
                    .ok_or_else(|| anyhow::anyhow!("missing scoped session folder"))?;
                let tools = scope.take(agent_id, &parent_chain, workspace)?;
                let mut settings = self.tool_config.clone();
                settings.command = aura_exec_tools::CommandPolicy::restricted();
                ToolExecutor::new(settings)
                    .with_only_tools(tools)
                    .with_caller_permissions(config.policy.agent_permissions.clone())
                    .with_tool_permission_context(
                        config.policy.user_default.clone(),
                        config.policy.agent_override.clone(),
                    )
            }
            None => self.standard_executor(dispatcher, agent_id, parent_chain),
        };
        if let Some(folder) = folder {
            config.workspace_base = folder;
        }
        if config.host_access_at_yolo
            && self
                .hub
                .hub()
                .is_some_and(|hub| event_loop::channels::is_coordinator_agent(&hub, agent_id))
        {
            restrict_coordinator(&mut config, &mut executor);
        }
        let mut executor_router = ExecutorRouter::new();
        executor_router.add_executor(Arc::new(executor));
        if let Some(approvals) = &self.approvals {
            approvals.set_folder(agent_id, config.workspace_base.clone());
        }
        Ok(Kernel::new(
            Arc::clone(&self.store),
            Arc::clone(&self.provider),
            executor_router,
            config,
            agent_id,
        )?)
    }

    fn standard_executor(
        &self,
        dispatcher: &Arc<dyn SubagentDispatchHook>,
        agent_id: AgentId,
        parent_chain: Vec<AgentId>,
    ) -> ToolExecutor {
        let chain = std::iter::once(agent_id)
            .chain(parent_chain.iter().copied())
            .collect();
        let file_hook = self.files.hook(chain, Some(self.commands.clone()));
        let command_output =
            event_loop::TerminalCommandOutput::new(self.commands.clone(), agent_id);
        let mut executor = ToolExecutor::new(self.tool_config_for(agent_id))
            .with_caller_permissions(AgentPermissions::full_access())
            .with_parent_chain(parent_chain)
            .with_subagent_dispatch_hook(Arc::clone(dispatcher))
            .with_background_process_hook(Arc::clone(&self.background))
            .with_file_change_hook(file_hook)
            .with_command_output_hook(Arc::new(command_output))
            .with_preship_hook(Arc::new(event_loop::factory::runner::RunnerPreship));
        let host_hooks = self
            .agents
            .as_ref()
            .map(|agents| agents.hooks_for(agent_id));
        if let Some(hooks) = &host_hooks {
            executor = executor.with_spawn_hook(hooks.clone());
        }
        let peers = Arc::new(event_loop::PeerHooks::new(
            self.hub.clone(),
            agent_id,
            host_hooks,
        ));
        executor = executor
            .with_agent_control_hook(peers.clone())
            .with_agent_read_hook(peers);
        self.register_own_tools(&mut executor);
        self.web_tools.register(&mut executor);
        if let Some(integrations) = crate::integrations::get() {
            integrations.register_tools(&mut executor, &agent_id.to_hex(), None);
        }
        executor
    }
}

/// Whether `agent_id` or an agent of `parent_chain` is one of `members`.
pub(super) fn acts_in_channel(
    members: &HashSet<AgentId>,
    agent_id: AgentId,
    parent_chain: &[AgentId],
) -> bool {
    std::iter::once(&agent_id)
        .chain(parent_chain)
        .any(|agent| members.contains(agent))
}

/// Apply the same ceiling at dispatch as in the catalog, even for an
/// unadvertised call under elevated approval. No host-wide file reads.
pub(super) fn restrict_coordinator(config: &mut KernelConfig, executor: &mut ToolExecutor) {
    config.host_access_at_yolo = false;
    executor.restrict_to_workspace(|name| {
        crate::agent_definitions::COORDINATOR_TOOLS.contains(&name)
            || aura_exec_tools::memory::MEMORY_TOOL_NAMES.contains(&name)
    });
}
