//! What an [`AgentHub`] is built from.

use super::*;

/// Parts of an [`AgentHub`] other than the kernel factory.
pub struct AgentHubParts {
    pub registry: AgentRegistry,
    pub definitions: AgentDefinitions,
    pub skills: SkillManager,
    pub base: TurnBase,
    pub commands: mpsc::Sender<UiCommand>,
    pub(crate) long_run: LongRunSettings,
    /// Mode agents start in
    pub mode: PermissionMode,
    /// Approval level agents start at
    pub approval: aura_ui::ApprovalLevel,
    /// The prompter the agents' kernels ask, if any
    pub approvals: Option<Arc<TerminalApprovals>>,
    pub instructions: ProjectInstructions,
    /// Lists turns, spawns and background work in the Processes tab.
    pub processes: Arc<ProcessTable>,
    /// Runs the agents `spawn_agent` starts; `None` leaves the tool out.
    pub agents: Option<TerminalAgents>,
    /// Shared with the kernels' [`super::UiRecordObserver`].
    pub record_panel: RecordPanelAgent,
    /// Records each agent's runs.
    pub traces: Arc<Traces>,
    /// Gate's table; the kernels' record observer must include it so it sees every outcome.
    pub gate: Arc<GateLive>,
    /// Channels, in the same database as the registry's agent rows; `None` leaves channels out.
    pub channels: Option<ChannelStore>,
    /// Workflows, in the same database; `None` leaves them out.
    pub workflows: Option<aura_store_db::workflows::WorkflowStore>,
    /// The release feed, in the same database; `None` leaves it out.
    pub release_feed: Option<aura_store_db::release_feed::ReleaseFeedStore>,
    /// The Notes app's service; `None` leaves Notes out.
    pub notes: Option<crate::notes::NotesHandle>,
}

impl AgentHubParts {
    /// The channel posts' summaries, kept in the registry's data
    /// directory.
    pub(super) fn post_summaries(
        &self,
    ) -> Arc<crate::event_loop::channels::summaries::PostSummaries> {
        Arc::new(crate::event_loop::channels::summaries::PostSummaries::new(
            self.channels.clone(),
            Some(self.registry.data_dir()),
        ))
    }
}

impl AgentHub {
    /// Where this hub runs, once set (`event_loop::cloud_mode`).
    pub(in crate::event_loop) fn hub_mode_cell(
        &self,
    ) -> &std::sync::OnceLock<crate::hub_mode::HubMode> {
        &self.hub_mode
    }
}
