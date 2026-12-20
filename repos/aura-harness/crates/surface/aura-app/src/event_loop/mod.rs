//! Event processing loop for the terminal UI mode.
//!
//! Agents work in parallel: each turn runs on its own task (see
//! [`turns`]), so the loop keeps handling the UI while agents work, and the
//! user can switch to another agent and give it work too. Each agent does
//! one thing at a time. A message for an agent in the middle of a turn
//! goes into that turn (see [`steering`]); other work waits for it. So
//! do notices from work running in the background (see [`notices`]):
//! commands, `task` spawns and agents the agent started, all listed in
//! the Processes tab (see [`processes`]).

pub(crate) mod agent_events;
pub(crate) mod agents;
pub(crate) mod approvals;
mod attachments;
pub mod auth;
mod bench;
mod bench_source;
mod billing;
pub(crate) mod channel_target;
pub(crate) mod channels;
pub(crate) mod checkpoints;
mod cloud;
pub(crate) mod cloud_mode;
pub(crate) mod command_output;
mod compare;
pub(crate) mod coordinator_view;
mod delivery;
pub(crate) mod factory;
pub(crate) mod flow;
mod flow_builder;
pub(crate) mod gate;
mod gather;
mod github;
pub(crate) mod handlers;
pub(crate) mod host;
pub(crate) mod hud;
mod hud_pricing;
mod idle_sessions;
pub(crate) mod inbox;
pub(crate) mod keep_going;
mod lifecycle;
pub(crate) mod local_git;
mod log_view;
pub(crate) mod mail;
mod member_todos;
pub(crate) mod mode_tools;
pub(crate) mod model_tools;
pub(crate) mod modes;
pub(crate) mod uploads;
mod wind_down;
pub(crate) use modes::Permissions;
pub(crate) mod notices;
pub(crate) mod origin;
pub(crate) mod os_processes;
mod pacing;
pub(crate) mod plan_mode;
pub(crate) mod policies;
mod power_stop;
pub(crate) mod processes;
pub(crate) mod programmed;
mod queue;
pub(crate) mod record_ui;
pub(crate) mod recover;
pub(crate) mod release_feed;
pub(crate) mod repo;
pub(crate) mod restart_pace;
mod rewind;
mod run;
pub(crate) mod run_command;
mod side_panels;
mod stalls;
pub(crate) mod standing;
mod start_work;
mod startup;
pub(crate) mod steering;
pub(crate) mod subagents;
mod swarm_log;
pub(crate) mod task_check;
pub(crate) mod tasks;
pub(crate) mod timing;
mod titles;
pub(crate) mod trace;
pub(crate) mod turns;
mod ui_events;
pub(crate) mod user_terminal;
mod workflows;

pub(crate) use agent_events::forward_agent_events;
pub use agents::{AgentSession, KernelBuilder, KernelFactory};
pub use approvals::TerminalApprovals;
pub use channels::surface::tool::PostToChannelTool;
pub(crate) use cloud::cloud_home;
#[cfg(test)]
pub(crate) use cloud::forward_followed;
pub use command_output::TerminalCommandOutput;
pub use coordinator_view::actions::{ActionKind, QueueActionTool};
pub use coordinator_view::lease::{QueueLeaseTool, QueueReleaseLeaseTool};
pub use coordinator_view::machines::{CloudReplaceTool, CloudStatusTool};
pub use coordinator_view::member_log::MemberLogTool;
pub use coordinator_view::members::ManageMembersTool;
pub use coordinator_view::runner::QueueRunnerTool;
pub use coordinator_view::sign_in::RefreshSignInTool;
pub use coordinator_view::work::{WorkKind, WorkTool};
pub use coordinator_view::{ChannelTasksTool, QueueStatusTool};
pub(crate) use delivery::deliver_with_attachments;
pub use flow::{FlowFeed, FlowInbox};
pub use gate::subtask::GateBase;
pub use host::{TerminalAgents, TerminalChildKernels};
pub use inbox::{AssignTool, HubLink, PeerHooks};
pub use local_git::tool::LocalGitTool;
pub use mode_tools::{ModeTool, ModeToolKind};
pub use model_tools::{ModelPickerTool, ModelToolKind};
pub use processes::{BackgroundCommands, ProcessTable};
pub use record_ui::{FanoutObserver, RecordPanelAgent, UiRecordObserver};
pub use subagents::DefinitionSkills;
pub use subagents::{AgentHub, AgentHubParts, TurnBase};
pub use trace::Traces;
pub use uploads::media::{GenerateMediaTool, PublishMediaTool};

use crate::model_selection::ModelSelection;
use aura_agent::AgentLoop;
use aura_agent_kernel::Kernel;
use aura_auth::{AuthManager, PendingLink};
use aura_core_types::{AgentId, Transaction};
use aura_ui::{UiCommand, UiEvent};
use delivery::{start_next, submit};
#[cfg(test)]
use lifecycle::shut_down;
use lifecycle::{handle_completion, handle_work_done};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use turns::WorkDone;
use ui_events::handle_ui_event;

/// How long quitting waits for cancelled turns to record how they ended.
/// A cancel ends a turn within milliseconds, or within the 2 s file
/// writes already under way get to settle; its foreground commands are
/// killed. A turn still going after this resumes from its last
/// checkpoint on the next start.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(3);

/// How long quitting waits for the Processes tab's save and the run
/// traces' write-ups, which run at the same time once the turns ended.
const SAVE_GRACE: Duration = Duration::from_millis(1500);

/// How long `SessionTask::finish` waits for the loop to end once told to
/// quit: the [`SHUTDOWN_GRACE`] its turns get to end and save their
/// sessions, then the [`SAVE_GRACE`] of the saves after them, and a
/// little for the saved inbox's write. It must stay longer than both,
/// or the turns still running at quit are dropped without saving.
pub(crate) const FINISH_GRACE: Duration = SHUTDOWN_GRACE
    .saturating_add(SAVE_GRACE)
    .saturating_add(Duration::from_millis(500));

/// Bundled dependencies for the event loop, reducing parameter count.
pub struct EventLoopContext<'a> {
    pub events: &'a mut mpsc::Receiver<UiEvent>,
    pub process_completions: mpsc::Receiver<Transaction>,
    pub commands: mpsc::Sender<UiCommand>,
    pub agent_loop: &'a mut AgentLoop,
    /// Session for the agent shown when the loop starts.
    pub session: AgentSession,
    /// Agents, permanent agents, the kernel factory and the Processes
    /// tab's table, shared with spawns.
    pub hub: Arc<AgentHub>,
    /// Optional memory manager for prompt injection and result ingestion.
    pub memory_manager: Option<Arc<aura_context_memory::MemoryManager>>,
    /// Model selection already applied to `agent_loop`.
    pub models: ModelSelection,
    /// Sign-in state shared with the model provider.
    pub auth: Arc<AuthManager>,
    /// Tool calls waiting for the user's answer.
    pub approvals: Arc<TerminalApprovals>,
    /// Feed of the GRAPH tab, when the kernels report to one.
    pub flow: Option<Arc<FlowFeed>>,
    /// Cancelled by `SessionTask::finish` once the UI is gone; the loop
    /// then shuts down exactly as on [`UiEvent::Quit`]. The UI's end of
    /// `events` may still be open then, so its closing can't be the
    /// signal.
    pub quit: CancellationToken,
    /// The main store, for cloud agents' record mirror; `None` leaves
    /// cloud agents off.
    pub cloud_store: Option<Arc<dyn aura_store_db::Store>>,
}

/// Mutable state threaded through all event handlers.
pub(super) struct LoopState<'a> {
    pub(super) commands: &'a mpsc::Sender<UiCommand>,
    pub(super) events: &'a mut mpsc::Receiver<UiEvent>,
    pub(super) agent_loop: &'a mut AgentLoop,
    pub(super) memory_manager: Option<Arc<aura_context_memory::MemoryManager>>,
    pub(super) models: ModelSelection,
    /// The agent the UI is showing.
    pub(super) active: AgentId,
    /// Sessions of the opened agents with no work in flight. An agent at
    /// work has its session on the task doing the work.
    pub(super) idle: HashMap<AgentId, AgentSession>,
    /// The idle agents, the most recently left idle first (see
    /// [`idle_sessions`])
    idle_order: std::collections::VecDeque<AgentId>,
    /// Work waiting for busy agents, oldest first
    queued: queue::WorkQueues,
    /// Where agent work reports that it ended
    work_done: mpsc::Sender<WorkDone>,
    /// Work started by the loop that hasn't ended yet
    in_flight: usize,
    pub(super) hub: Arc<AgentHub>,
    pub(super) processes: Arc<ProcessTable>,
    pub(super) auth: Arc<AuthManager>,
    /// Plan sign-in waiting for a pasted code.
    pub(super) pending_link: Option<PendingLink>,
    pub(super) approvals: Arc<TerminalApprovals>,
    /// The comparison waiting for `/compare go`, and the one running.
    pub(super) compare: compare::CompareState,
    /// Feed of the GRAPH tab.
    pub(super) flow: Option<Arc<FlowFeed>>,
    /// Cloud agents: the hub, who is moving, cloud turns in flight.
    pub(super) cloud: cloud::CloudState,
    /// Id of the channel on screen, between `UiEvent::OpenChannel` and
    /// `UiEvent::CloseChannel`.
    pub(super) open_channel: Option<String>,
    /// The user's terminal of each chat (see [`user_terminal`])
    pub(super) terminals: Arc<user_terminal::Terminals>,
    /// The job filling the panels beside the chat of the agent on screen
    /// (see [`side_panels`])
    side_panels: Option<tokio::task::JoinHandle<()>>,
    /// The billing action running, with its watch; a new one aborts it
    /// (see [`billing`])
    billing_watch: Option<tokio::task::AbortHandle>,
    /// The `/github connect` waiting for the link; a new one aborts it
    /// (see [`github`])
    github_poll: Option<tokio::task::AbortHandle>,
}

impl LoopState<'_> {
    /// Kernel of `agent_id`, whether it is idle or at work.
    pub(super) fn kernel_for(&self, agent_id: AgentId) -> Option<Arc<Kernel>> {
        // A cloud agent's writer is its machine's kernel; nothing here
        // may write for it (rewinds, sign-in notices) until it is back.
        if self.cloud.node_writes(agent_id) {
            return None;
        }
        self.idle
            .get(&agent_id)
            .map(|s| Arc::clone(&s.kernel))
            .or_else(|| self.hub.running_kernel(agent_id))
    }

    /// Keep the sessions of finished spawns so switching to them resumes
    /// their conversation on the kernel that wrote it, then start any work
    /// that was waiting for them.
    ///
    /// A spawn whose work was dropped mid-run (its parent's turn was
    /// cancelled) lost its session with it. Its session is reopened from
    /// the record here, so an agent with no work in flight has a session
    /// in `idle` again once this has run. If that fails it stays without
    /// one: `activate_agent` and `start_work` open a missing session
    /// lazily, and the other handlers only warn.
    async fn park_finished_spawns(&mut self) {
        for session in self.hub.take_finished() {
            let agent_id = session.agent_id();
            self.idle.insert(agent_id, session);
            start_next(self, agent_id).await;
            idle_sessions::left_idle(self, agent_id).await;
        }
        for agent_id in self.hub.take_abandoned() {
            if self.idle.contains_key(&agent_id) || self.hub.is_running(agent_id) {
                continue;
            }
            // `open_session` logs why it failed; the queued work below
            // retries the open and reports it in the agent's chat.
            if let Ok(session) = agents::open_session(self, agent_id) {
                self.idle.insert(agent_id, session);
            }
            start_next(self, agent_id).await;
        }
    }

    /// Point the terminal's config at the model the next turn runs on
    /// (Gate's pick when Gate is selected) and publish it as the base for
    /// turns and spawned agents.
    fn sync_turn_base(&mut self) {
        self.models.refresh_route(self.agent_loop.config_mut());
        let config = self.agent_loop.config_mut().clone();
        let mut base = subagents::lock(&self.hub.base);
        base.config = config;
        base.limits = self.models.limits();
        base.gate = GateBase::of(&self.models);
    }

    /// The agent named by hex id `agent_hex`, or the active agent when the
    /// UI didn't name a valid one.
    fn agent_or_active(&self, agent_hex: &str) -> AgentId {
        AgentId::from_hex(agent_hex).unwrap_or(self.active)
    }
}

/// Run the event processing loop.
///
/// Handles user messages from the UI and process completion events.
pub async fn run_event_loop(ctx: EventLoopContext<'_>) -> anyhow::Result<()> {
    let commands = ctx.commands.clone();
    let publisher = processes::spawn_publisher(Arc::clone(&ctx.hub.processes), commands.clone());
    let (done_tx, done_rx) = mpsc::channel::<WorkDone>(64);
    let (mut state, process_completions, quit) = LoopState::open(ctx, &commands, done_tx);
    let (link_tx, link_rx) = mpsc::channel::<auth::LinkOutcome>(4);
    let mut inbox = Inbox {
        done_rx,
        process_completions,
        notice_rx: state.hub.take_notices(),
        mail_rx: state.hub.open_mail(),
        link_rx,
        link_tx,
        quit,
    };
    if let Some(integrations) = crate::integrations::get() {
        // Render Network transfers end off the loop: their agents hear
        // of it as notices.
        integrations.set_transfer_notices(state.hub.notices.clone());
    }
    factory::service::start(Arc::clone(&state.hub), commands.clone(), inbox.quit.clone());
    checkpoints::start(Arc::clone(&state.hub), commands.clone(), inbox.quit.clone());
    swarm_log::start(&state.hub, inbox.quit.clone());
    programmed::start_supervisor_watch(&state.hub, commands.clone(), inbox.quit.clone());
    local_git::start(&state.hub, commands.clone(), inbox.quit.clone());
    state.hub.name_agents();
    state.hub.record_panel.set(state.active);
    // Before the loop takes UI events: restored work keeps its place
    // ahead of new work, and a cloud agent's work never starts here.
    let restored = inbox::restore_saved(&mut state).await;
    cloud::mark_saved_agents(&state).await;
    local_git::refresh(&state).await;
    channel_target::refresh(&state.hub);
    let mut startup = startup::Startup::new(restored);

    let end = run::run_loop(&mut state, &mut inbox, &mut startup).await;
    let ending = wind_down::Ending {
        end,
        done_rx: &mut inbox.done_rx,
        quit: &inbox.quit,
        publisher: Some(publisher),
    };
    wind_down::wind_down(&mut state, ending).await;
    Ok(())
}

/// What the loop listens to besides the UI's events.
struct Inbox {
    done_rx: mpsc::Receiver<WorkDone>,
    process_completions: mpsc::Receiver<Transaction>,
    notice_rx: mpsc::UnboundedReceiver<notices::Notice>,
    mail_rx: mpsc::UnboundedReceiver<mail::MailItem>,
    link_rx: mpsc::Receiver<auth::LinkOutcome>,
    link_tx: mpsc::Sender<auth::LinkOutcome>,
    quit: CancellationToken,
}

impl<'a> LoopState<'a> {
    /// The loop's state for `ctx`, with the completions and quit token the
    /// loop listens to.
    fn open(
        ctx: EventLoopContext<'a>,
        commands: &'a mpsc::Sender<UiCommand>,
        work_done: mpsc::Sender<WorkDone>,
    ) -> (Self, mpsc::Receiver<Transaction>, CancellationToken) {
        let EventLoopContext {
            events,
            process_completions,
            commands: _,
            agent_loop,
            session,
            hub,
            memory_manager,
            models,
            auth,
            approvals,
            flow,
            quit,
            cloud_store,
        } = ctx;
        let active = session.agent_id();
        let terminals =
            user_terminal::Terminals::kept_under(subagents::lock(&hub.registry).data_dir());
        let state = LoopState {
            commands,
            events,
            agent_loop,
            memory_manager,
            models,
            active,
            idle: HashMap::from([(active, session)]),
            queued: queue::WorkQueues::counted(hub.standing.counts()),
            work_done,
            in_flight: 0,
            processes: Arc::clone(&hub.processes),
            hub,
            auth,
            pending_link: None,
            approvals,
            compare: compare::CompareState::in_aura_home(
                &std::env::current_dir()
                    .unwrap_or_default()
                    .join("aura_data"),
            ),
            flow,
            cloud: cloud::CloudState::new(cloud_store),
            open_channel: None,
            terminals: Arc::new(terminals),
            side_panels: None,
            billing_watch: None,
            github_poll: None,
            idle_order: std::collections::VecDeque::new(),
        };
        (state, process_completions, quit)
    }
}

// Names the tests use through `use super::*`.
#[cfg(test)]
use {aura_core_types::RouteReason, aura_model::ToolDefinition, steering::SteerSource};

#[cfg(test)]
mod tests;
