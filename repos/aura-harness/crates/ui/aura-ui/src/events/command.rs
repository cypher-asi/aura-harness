//! Commands the application logic sends to the UI.

use super::*;
use crate::mode_command::{ApprovalLevel, PermissionMode};
use std::path::PathBuf;

/// Commands sent from the application logic to the UI.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[allow(clippy::large_enum_variant)]
pub enum UiCommand {
    /// Set the status message
    SetStatus(String),
    /// Append text to the current streaming message (the model's output).
    AppendText(String),
    /// Start a new streaming message (clears any pending streaming content).
    StartStreaming,
    /// Finalize the streaming message and display it.
    FinishStreaming,
    /// The models of the turn so far and the level they thought at, for
    /// the replies shown since the last user message (sent again as each
    /// model call finishes)
    SetReplyModel {
        /// The models the turn ran on and their thinking level, e.g.
        /// `claude-sonnet-5-5 ×2 · high thinking · gate: claude-haiku-5-5`.
        /// The level is left out when the turn's calls recorded none.
        model: String,
        /// Tokens and cost of all the turn's calls, when any reported usage
        usage: Option<CallUsage>,
        /// Those tokens split by the sign-in that paid for them, in the
        /// order each was first used
        sources: Vec<SourceUsage>,
    },
    /// Append text to the current thinking block (extended thinking, live).
    AppendThinking(String),
    /// Start a new thinking block.
    StartThinking,
    /// Finalize the thinking block.
    FinishThinking,
    /// Show a new message
    ShowMessage(MessageData),
    /// Show a tool execution card
    ShowTool(ToolData),
    /// Replace a running tool's arguments (they stream in as partial JSON)
    UpdateToolArgs {
        /// Tool use ID
        id: String,
        /// Arguments as JSON so far
        args: String,
    },

    /// The policy decision on a tool call, e.g. `allowed by user.on`. Shown
    /// with the call; as a `policy: <tool> …` line if the call isn't shown.
    ToolPolicy {
        /// Tool use ID
        id: String,
        /// Tool name
        tool: String,
        /// Verdict and deciding rule
        decision: String,
    },

    /// A tool call failed and is about to be retried
    ToolRetrying {
        /// Tool use ID
        id: String,
        /// 1-based attempt about to run
        attempt: u32,
        /// Total attempts allowed
        max_attempts: u32,
    },

    /// What a running command call just printed, shown in its block until its result arrives
    ToolOutput {
        /// Tool use ID
        id: String,
        /// The next piece of output, possibly with ANSI styling
        chunk: String,
    },

    /// What a file-changing tool call did to its file, as diff hunks shown in the call's block
    ToolDiff {
        /// Tool use ID
        id: String,
        /// Unified diff hunks
        diff: String,
    },

    /// Show file changes in the chat
    ShowDiff {
        /// What the changes are, e.g. which turn made them
        title: String,
        /// One entry per changed file
        files: Vec<FileDiffData>,
    },

    /// A machine coming up, or an agent moving between machines, shown as
    /// a live boot console in the chat. The first update for an `id` adds
    /// the console; later ones change it.
    Boot {
        /// Console id
        id: String,
        /// What changed
        update: BootUpdate,
    },

    /// Update a tool's completion status
    CompleteTool {
        /// Tool use ID
        id: String,
        /// Result content
        result: String,
        /// Whether the tool succeeded
        success: bool,
    },

    /// What the shell command from the last [`UiEvent::RunCommand`] just
    /// printed, while it is still running
    CommandOutput {
        /// The next piece of terminal output, possibly with ANSI styling
        chunk: String,
    },

    /// Output of the shell command from the last [`UiEvent::RunCommand`]
    CommandFinished {
        /// Terminal output, possibly with ANSI styling
        output: String,
        /// Exit code when the command failed
        exit_code: Option<i32>,
    },

    /// Request user approval for a tool. The agent's turn waits for the answer.
    RequestApproval {
        /// Approval request ID, sent back with the answer
        id: String,
        /// Tool name
        tool: String,
        /// Description of the action
        description: String,
        /// What "always allow" would allow from now on, e.g. "`cargo test`
        /// commands in this project"
        always: String,
    },

    /// The approval with this ID stopped waiting (it timed out or the turn was cancelled)
    CloseApproval(String),

    /// The agent's work mode
    SetMode(PermissionMode),

    /// The agent's approval level
    SetApproval(ApprovalLevel),

    /// Show an error notification
    ShowError(String),

    /// Show a success notification
    ShowSuccess(String),

    /// Show a warning notification
    ShowWarning(String),

    /// Mark the current operation as complete
    Complete,

    /// The agent started a turn the chat didn't start itself (a queued
    /// message, or a task from the agent that spawned it)
    TurnStarted {
        /// Message to show, and who sent it, when the chat doesn't show it yet
        prompt: Option<ShownPrompt>,
    },

    /// A message the user sent to a busy agent went into its running turn
    UserSteered(String),
    /// Another agent's inbox message reached this agent's running turn
    MailSteered(SteeredMail),
    /// How storing the attachments of the user's oldest message still sending went
    Uploads(UploadOutcome),

    /// Usage of one model call, added to the agent's session totals
    CallStats(CallStats),
    /// Older history was summarized to free context; the text says how much
    Compacted(String),
    /// The agent's todo list
    SetTodos(Vec<TodoView>),
    /// Delete of this stable id was sent into a running turn; await its list.
    TodoDeleteSteered(String),
    /// Delete of this stable id was handled at rest or refused; use the latest list.
    TodoDeleteFinished(String),
    /// The agent's background jobs
    SetJobs(Vec<JobView>),
    /// The messages and commands waiting for the agent's current work,
    /// in the order they will run (oldest first)
    SetQueue(Vec<QueuedItemView>),
    /// What the agent's context is made of, as of its last turn
    SetContext(ContextView),
    /// Usage of the agent's session so far, when it is opened or resumed
    SetSessionTotals(SessionTotals),
    /// The project instruction files the agent's turns load
    SetInstructions(Vec<InstructionFileView>),
    /// The policy the agent's kernel enforces now, for the POLICIES tab
    SetPolicies(PolicyView),
    /// A message one agent sent another, for the INBOX tab. Global like
    /// [`Self::SetProcesses`]: the UI files it under its thread and shows
    /// it while either agent is in the run on screen.
    AddMail(MailView),
    /// A better subject for thread `thread_id`, written by the title model
    /// after its first message. Global like [`Self::AddMail`]; it replaces
    /// the subject the thread's messages carry, whichever arrives first.
    SetThreadSubject {
        /// The thread named
        thread_id: String,
        /// Its subject, in place of the one its messages carry
        subject: String,
    },

    /// A short line of what an agent is doing, for one live step
    SetNowLine(NowLine),

    /// A command for the chat of one agent. Agents work in parallel, so
    /// anything an agent's turn sends is addressed to it; the UI applies it
    /// to that agent's chat whether or not it is on screen.
    ForAgent {
        /// Agent ID (hex encoded)
        agent_id: String,
        /// Command for that agent's chat
        command: Box<UiCommand>,
    },

    /// Clear the conversation
    ClearConversation,

    /// A new record was added to the kernel
    NewRecord(RecordSummary),

    /// An agent's memory transactions, for the MEMORY tab
    Memories(MemoryLog),

    /// Update the listed projects, in list order. Sent before the
    /// [`Self::SetAgents`] that lists their agents.
    SetProjects(Vec<ProjectSummary>),

    /// What a [`UiEvent::CreateProject`] opened, before the lists show it
    ProjectOpened(ProjectOpened),

    /// Update the list of agents in the swarm, project by project
    SetAgents(Vec<AgentSummary>),

    /// Update the Archive: archived agents, each followed by the agents
    /// under it. `depth` counts from the archived agent and `project`
    /// names the project it came from.
    SetArchivedAgents(Vec<AgentSummary>),

    /// Set the currently active agent
    SetActiveAgent(String),

    /// The session could not make the agent with this hex id the active
    /// one (its session failed to open). A UI that already switched to it
    /// on screen goes back to the agent the session last confirmed, so it
    /// never waits for a [`Self::SetActiveAgent`] that will not come.
    SwitchFailed(String),

    /// Sent inside [`Self::ForAgent`] instead of a
    /// [`Self::LoadConversation`] when the session leaves the agent's chat
    /// as it is: the agent is running, so the chat the UI holds is live
    /// and a reload would drop what is streaming. It ends the chat's
    /// loading state.
    ChatReady,

    /// Update the list of permanent agents
    SetAgentDefinitions(Vec<AgentDefinitionSummary>),

    /// Update the running instances of the programmed agents
    SetProgrammedInstances(Vec<crate::events::ProgrammedInstance>),

    /// Suspend the UI and open a file in the user's editor
    OpenEditor(PathBuf),

    /// Clear records (when switching agents)
    ClearRecords,

    /// Replace the Record panel with these records, oldest first (when
    /// loading history or switching agents). One command instead of a
    /// [`Self::ClearRecords`] and a [`Self::NewRecord`] per record, so a
    /// long history fits in a bounded command channel. Only the newest
    /// [`MAX_RECORDS`] are kept.
    SetRecords(Vec<RecordSummary>),

    /// Replace the conversation with an agent's history (when switching agents)
    LoadConversation(Vec<MessageData>),

    /// Set the sandbox directory shown in the Sandbox panel (the active agent's workspace)
    SetSandboxRoot(PathBuf),
    /// The folder the active chat's terminal is in, for its prompt
    SetShellDir(PathBuf),

    /// Show the active agent's machine in the Sandbox panel, its
    /// workspace there at this path: directories are listed by asking
    /// ([`UiEvent::ListSandbox`]), never read here
    SetSandboxRemote(PathBuf),
    /// What a directory of the active agent's machine holds, asked for
    /// with [`UiEvent::ListSandbox`]
    SandboxListing {
        /// The directory, as asked for
        dir: PathBuf,
        /// Its entries, or why it could not be listed
        entries: Result<Vec<crate::sandbox::RemoteEntry>, String>,
    },
    /// A file of the active agent's machine, asked for with [`UiEvent::ReadSandboxFile`]
    SandboxFile {
        /// The file, as asked for
        path: PathBuf,
        /// Its text, or why it could not be read
        text: Result<String, String>,
    },
    /// A file of an agent's machine, asked for with [`UiEvent::ReadAgentFile`]
    AgentFile(AgentFileText),
    /// Media fetched for [`UiEvent::FetchMedia`]
    MediaFetched(MediaFetched),

    /// Replace the Processes tab: everything running, plus recently finished work
    SetProcesses(Vec<ProcessSummary>),

    /// Replace the run graph and show it over the chat panel
    GraphLoad {
        /// Run the nodes belong to
        run_id: String,
        /// Nodes in parent-before-child order
        nodes: Vec<TraceNode>,
    },

    /// Add or update nodes of the run graph while the run is live.
    /// Ignored when the graph shows a different run. Sent inside
    /// [`UiCommand::ForAgent`], it also feeds that agent's TRACE tab.
    GraphUpsert {
        /// Run the nodes belong to
        run_id: String,
        /// New or changed nodes, parents before children
        nodes: Vec<TraceNode>,
    },

    /// Replace the flow of the GRAPH tab. Ignored by a UI showing another
    /// agent.
    FlowLoad {
        /// Hex id of the agent the flow was asked for
        agent_id: String,
        /// That agent, then every agent it spawned
        lanes: Vec<FlowLane>,
        /// Nodes, oldest first within each agent
        nodes: Vec<FlowNode>,
    },

    /// Add or update lanes and nodes of the flow as agents work. Ignored
    /// by a UI whose GRAPH tab shows another agent's flow.
    FlowUpsert {
        /// Hex id of the agent the flow was asked for
        agent_id: String,
        /// Agents that joined the flow
        lanes: Vec<FlowLane>,
        /// New nodes and updates to earlier ones ([`FlowNode::merge`])
        nodes: Vec<FlowNode>,
    },

    /// Replace the BENCH tab's list with every benchmark, of every tree,
    /// oldest first
    BenchList { benches: Vec<BenchView> },

    /// A benchmark started or changed; add it to the BENCH tab or replace
    /// it there
    BenchUpsert(Box<BenchView>),

    /// The sessions of `agent_id` the BENCH tab can replay, newest first,
    /// and the built-in example tasks it can run, in the order a
    /// benchmark takes them. Ignored by a form starting from another
    /// agent.
    BenchSessions {
        agent_id: String,
        sessions: Vec<BenchSession>,
        examples: Vec<BenchExample>,
    },

    /// What the benchmark the BENCH tab set up for `agent_id` should cost,
    /// waiting to be started; or why it could not be set up
    BenchEstimate {
        agent_id: String,
        estimate: Result<String, String>,
    },
    /// What a BENCH tab action did (pick, apply, dismiss, ...), or why it
    /// could not
    BenchNotice(Result<String, String>),
    /// LOG tab for `view.agent_id`, ignored while showing another agent.
    LogView(Box<LogView>),
    /// Why the LOG tab of `agent_id` has nothing to show.
    LogNotice { agent_id: String, notice: String },

    /// Set the API status (URL and whether it's active)
    SetApiStatus {
        /// API URL
        url: Option<String>,
        /// Whether the API is active
        active: bool,
    },

    /// Postgres sync status in the header, or `None` to clear it.
    SetDbSync(Option<String>),
    /// Whether the phone link (Settings › Account) is on now: sent at the
    /// start and after each [`UiEvent::SetPhoneLink`]
    SetPhoneLink(bool),
    /// Local usage snapshots of this identity's subscription accounts.
    SetPlanUsage(Vec<PlanUsageView>),
    /// Result of an explicit check. A failed check leaves prior readings intact.
    PlanUsageChecked { link_id: String, ok: bool },
    /// A power stop moved on (`UiEvent::PowerStop`); every tab shows it
    PowerProgress(PowerProgress),

    /// Update the model selector contents and the current model
    SetModels {
        /// Selectable models, in display order
        options: Vec<ModelOptionView>,
        /// Id of the selected model (`gate` when Gate picks it)
        current: String,
        /// Gate's pick for the next turn, e.g. `claude-sonnet-4-6 (claude plan)`; `None` if pinned
        route: Option<String>,
        /// Display name of the logged-in user, `None` when browsing as guest
        user: Option<String>,
        /// The ZID account's email, identity id and sign-in time; `None` when unknown
        account: Option<ZidAccountView>,
        /// Every linked plan of the identity, usable or not, in link order
        linked: Vec<LinkedPlanView>,
        /// Labels of the linked plans that can serve requests (e.g. "Claude")
        plans: Vec<String>,
        /// Thinking level pinned for every turn (`high`, ...); `None`: each model picks
        thinking: Option<String>,
    },

    /// Ask the user to paste the code shown by `provider`'s sign-in page
    PromptLinkCode {
        /// Provider label shown in the prompt
        provider: String,
    },
    /// Finish Grok's private Plans prompt without sending a message to chat.
    GrokLinkResult(Result<(), String>),
    /// Drop a pending model pick after linking.
    EndLink,

    /// The active agent's current plan, `None` when it has none
    SetPlan(Option<PlanView>),

    /// Every plan in the active agent's workspace, newest first
    SetPlans(Vec<PlanView>),

    /// Every task in the active agent's workspace, newest first
    SetTasks(Vec<TaskView>),

    /// A task in the active agent's workspace was started or moved on
    UpsertTask(TaskView),

    /// A plan in the active agent's workspace was written or moved on,
    /// by that agent or another working there
    UpsertPlan(PlanView),

    /// Where an agent runs, for its footer switch
    SetPlacement {
        /// Agent (hex id)
        agent_id: String,
        state: crate::host::PlacementState,
    },
    /// The HOST tab of the agent on screen
    SetHost(Box<crate::host::HostView>),
    /// The REPO tab of an agent; dropped unless it is the one on screen
    SetRepo(Box<crate::repo::RepoView>),
    /// Every channel that is not archived, in list order
    SetChannels(Vec<ChannelSummary>),
    /// The session finished what it does at startup in the background
    StartupDone,
    /// Something for one channel's tabs; see [`crate::events::ChannelCommand`]
    Channel(crate::events::ChannelCommand),
    /// Every integration, in the Integrations panel's order
    SetIntegrations(Vec<crate::events::IntegrationView>),
    /// The VAULT screen: every entry, without values
    SetVault(Box<crate::events::VaultView>),
    /// Entry `name`'s value for the clipboard; never drawn, never on the wire
    #[serde(skip)]
    CopySecret {
        /// The entry
        name: String,
        /// Its value
        value: crate::events::RevealedSecret,
    },
    /// Something about workflows; see [`crate::events::WorkflowUpdate`]
    WorkflowUpdate(crate::events::WorkflowUpdate),
    /// The release feed; see [`crate::events::ReleaseFeedUpdate`]
    ReleaseFeed(crate::events::ReleaseFeedUpdate),
    /// The Notes app; see [`crate::events::NotesUpdate`]
    Notes(crate::events::NotesUpdate),
    /// Profile's Billing; see [`crate::events::BillingUpdate`]
    Billing(crate::events::BillingUpdate),
    /// A TERMINAL tab's live shell (local only, never on the wire)
    #[serde(skip)]
    Terminal(crate::events::TerminalUpdate),
}
