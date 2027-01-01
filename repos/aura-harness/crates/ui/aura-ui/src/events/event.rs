//! Events the UI sends to the application logic.

use super::{AgentFileRequest, Attachment, BenchRequest, LogRequest, PowerStop, RewindScope};
#[cfg(doc)]
use super::{ProcessSummary, QueuedItemView, UiCommand};
use crate::mode_command::{ApprovalLevel, PermissionMode};
use std::path::PathBuf;

/// Events sent from the UI to the application logic.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum UiEvent {
    /// User submitted a message to an agent
    UserMessage {
        /// Agent the chat showed (hex id)
        agent_id: String,
        text: String,
        /// Whether the chat already shows the message. It doesn't when the
        /// agent was busy and the message waits for its turn.
        shown: bool,
        /// Images and files attached to the message; `text` holds an
        /// `[image N]` or `[file N]` chip for each
        attachments: Vec<Attachment>,
    },
    /// User typed a shell command to run in the agent's workspace
    RunCommand {
        /// Agent the chat showed (hex id)
        agent_id: String,
        command: String,
        /// Width of the terminal the command's output is shown in
        cols: u16,
    },
    /// User approved a pending tool request
    Approve(String),
    /// User approved a pending tool request and wants calls like it to run
    /// without asking in this project from now on
    ApproveAlways(String),
    /// User denied a pending tool request
    Deny(String),

    /// User picked the work mode of an agent (`/mode <name>`)
    SetMode {
        /// Agent the chat showed (hex id)
        agent_id: String,
        /// Mode for the agent's next tool calls
        mode: PermissionMode,
    },

    /// User picked the approval level of an agent (`/approval <level>`)
    SetApproval {
        /// Agent the chat showed (hex id)
        agent_id: String,
        /// Level for the agent's next tool calls
        level: ApprovalLevel,
    },

    /// User pressed Shift+Tab to move the agent with this hex id to the next approval level
    CycleApproval(String),

    /// User ran `/plan` for the agent with this hex id. Enters plan mode,
    /// or leaves it and returns to the mode from before when already there.
    TogglePlan(String),

    /// User requested to quit
    Quit,

    /// User picked Shut down or Restart in the power menu: stop all work
    /// at a safe point, check the build, report `UiCommand::PowerProgress`
    PowerStop(PowerStop),

    /// User requested status display
    ShowStatus,
    /// User asked what Gate has learned and how it routed lately (`/gate`)
    ShowGate,
    /// User requested help
    ShowHelp,
    /// User requested history (with optional count)
    ShowHistory(Option<usize>),
    /// User requested to clear the screen
    Clear,

    /// User cancelled the turn of the agent with this hex id
    Cancel(String),

    /// User asked to send the oldest queued message of the agent with this
    /// hex id now: a typed message goes into its running turn if that takes
    /// input, else the turn is cancelled and the message runs next.
    SendQueuedNow(String),

    /// User removed one queued message or command from an agent's queue
    RemoveQueued {
        /// Agent the queue belongs to (hex id)
        agent_id: String,
        /// [`QueuedItemView::id`] of the entry
        id: u64,
    },

    /// User edited the text of a queued message. Entries that aren't
    /// [`QueuedItemView::editable`] are left as they are.
    EditQueued {
        /// Agent the queue belongs to (hex id)
        agent_id: String,
        /// [`QueuedItemView::id`] of the entry
        id: u64,
        /// The message's new text
        text: String,
        /// Images and files attached in the edit, each chipped in `text`
        attachments: Vec<Attachment>,
    },

    /// User moved a queued entry to another place in the queue
    MoveQueued {
        /// Agent the queue belongs to (hex id)
        agent_id: String,
        /// [`QueuedItemView::id`] of the entry
        id: u64,
        /// Index the entry moves to, oldest first; clamped to the queue
        to: usize,
    },

    /// User asked to run one queued entry now: it moves to the front of
    /// the queue and runs as with [`Self::SendQueuedNow`].
    SendQueuedItemNow {
        /// Agent the queue belongs to (hex id)
        agent_id: String,
        /// [`QueuedItemView::id`] of the entry
        id: u64,
    },
    /// User changed one of an agent's todos by hand
    EditTodo(super::TodoEdit),
    /// User moved a message or to-do to another channel
    SendToChannel(super::ChannelMove),
    /// User stopped the commands the agent with this hex id is running;
    /// its turn goes on with what they printed
    StopCommand(String),

    /// User requested a new session (reset context)
    NewSession,

    /// User selected a different agent
    SelectAgent(String),

    /// A view that already holds the chat of the agent with this hex id
    /// came to the front (a tab of the desktop window). The agent becomes
    /// the active one, as with [`Self::SelectAgent`], but its chat is not
    /// sent again.
    FocusAgent(String),

    /// User requested the agent list
    RefreshAgents,

    /// User requested a new agent (with optional display name)
    CreateAgent(Option<String>),

    /// Open the exact selected folder, creating a project and default agent if needed.
    /// New Project switches to the agent; New Channel stays in the form.
    CreateProject {
        /// Folder the project's agents work in
        folder: PathBuf,
        /// Whether to show the project's agent
        switch: bool,
    },

    /// User asked for a new agent in the project with this id
    AddAgentToProject(String),

    /// User dragged projects into this order, by id. Projects it doesn't name keep their places.
    ReorderProjects(Vec<String>),

    /// User dragged the top-level agents of a project into this order
    ReorderAgents {
        /// Project id
        project_id: String,
        /// Hex ids of its top-level agents, in their new order
        order: Vec<String>,
    },

    /// User moved the agent with this hex id, and the agents under it, to the Archive
    ArchiveAgent(String),

    /// User brought the agent with this hex id back from the Archive
    RestoreAgent(String),

    /// User asked the held agent with this hex id (on a plan limit, a
    /// refused sign-in, or a failed turn or start) to try again now, as
    /// a coordinator's `manage_members` retry does
    RetryAgent(String),

    /// User confirmed taking the project with this id off the projects list
    RemoveProject(String),

    /// User started an instance of the named permanent agent
    InstantiateDefinition(String),

    /// User added an instance of the named permanent agent to the project
    /// that contains the active agent
    AddDefinitionToProject(String),

    /// User asked to edit the named permanent agent, or to create one (`None`)
    EditDefinition(Option<String>),
    /// User named a new permanent agent in NEW AGENT: make it and edit it
    CreateDefinition(String),

    /// User confirmed deleting the named permanent agent
    DeleteDefinition(String),

    /// The editor opened by [`UiCommand::OpenEditor`] exited
    DefinitionEdited(PathBuf),

    /// User asked something of a programmed agent's instance in AGENTS
    Programmed(crate::events::ProgrammedAction),

    /// Login credentials typed in the TUI (local only, never on the wire)
    #[serde(skip)]
    LoginCredentials { email: String, password: String },

    /// User requested ZID sign-out
    Logout,

    /// User asked to link a personal plan (`claude`, `chatgpt`). With `paste`, the provider
    /// shows a code to paste instead of redirecting to a local callback.
    LinkSubscription {
        /// Provider id
        provider: String,
        /// Use the paste-code flow
        paste: bool,
    },

    /// User pasted the code for the pending plan link
    LinkCode(String),
    /// User asked to unlink a personal plan: its id, then the account when named (`claude a@x.com`)
    Unlink(String),
    /// Read the provider's current usage for this linked account.
    RefreshPlanUsage(String),

    /// User requested auth status
    Whoami,

    /// User asked to unlock the OS keyring, showing its prompt (`/unlock-keyring`)
    UnlockKeyring,

    /// User asked where the app's log file is (`/log`)
    ShowLogPath,

    /// User selected a model by id
    SelectModel(String),

    /// User pinned the thinking level of every turn (`high`, `off`, ...);
    /// `None` lets each model pick its own
    SetThinking(Option<String>),

    /// User set where the agent on screen's `claude/*` calls go once the
    /// Claude plan's limit is reached (`/model fallback zos|off`, or
    /// `default` to follow `AURA_PLAN_LIMIT_FALLBACK` again); `None`
    /// asks what it is
    SetPlanFallback(Option<String>),

    /// User turned the phone link (Settings › Account) on or off; kept
    /// across restarts, answered with [`UiCommand::SetPhoneLink`]
    SetPhoneLink(bool),

    /// User confirmed killing the process with this [`ProcessSummary::id`]
    KillProcess(String),

    /// User asked for the run graph: the active conversation's run
    /// (`None`) or a recorded run by id or prefix
    OpenGraph(Option<String>),

    /// User opened the GRAPH tab for the agent with this hex id: send its
    /// flow, and keep it up to date
    OpenFlow(String),

    /// User opened the Kernel panel's POLICIES tab for the agent with this
    /// hex id: send the policy its kernel enforces now
    RequestPolicies(String),
    /// The Sandbox panel, showing the active agent's machine
    /// ([`UiCommand::SetSandboxRemote`]), needs this directory listed:
    /// answer with [`UiCommand::SandboxListing`]
    ListSandbox(PathBuf),
    /// User opened this file of the active agent's machine: answer with [`UiCommand::SandboxFile`]
    ReadSandboxFile(PathBuf),
    /// A chat link names a file of an agent's machine ([`AgentFileRequest`])
    ReadAgentFile(AgentFileRequest),
    /// A chat link names stored media (`aura-media:`): answer with [`UiCommand::MediaFetched`]
    FetchMedia(String),

    /// User labeled a recorded step (`seq`) or the whole run (`None`); positive is good
    LabelStep {
        run_id: String,
        seq: Option<u64>,
        value: f64,
    },

    /// User asked for the list of recorded runs
    ListRuns,
    /// User asked the agent with this hex id to build a plan: the given
    /// workspace-relative path, or the agent's latest plan
    BuildPlan {
        /// Agent the chat showed (hex id)
        agent_id: String,
        /// Plan file; `None` builds the agent's latest plan
        path: Option<String>,
    },

    /// User asked for the agent's earlier sessions (`None`), or to resume
    /// the one with this number in that list
    Resume {
        /// Agent the chat showed (hex id)
        agent_id: String,
        /// 1-based position in the list
        index: Option<usize>,
    },

    /// User asked to summarize the older history of an agent now
    Compact {
        /// Agent the chat showed (hex id)
        agent_id: String,
        /// What the summary should keep, in the user's words
        focus: Option<String>,
    },

    /// User asked an agent to write (or improve) its project's `AGENTS.md`
    InitProject {
        /// Agent the chat showed (hex id)
        agent_id: String,
    },

    /// User asked for the agent's turns (`turn: None`), or to rewind to
    /// before the turn with this number in that list
    Rewind {
        /// Agent the chat showed (hex id)
        agent_id: String,
        /// Turn number, as `/rewind` lists it
        turn: Option<usize>,
        /// What to put back
        scope: RewindScope,
    },

    /// User asked what the agent's latest turn changed in files, or the
    /// whole session with `session`
    Diff {
        /// Agent the chat showed (hex id)
        agent_id: String,
        /// Every change since the session started
        session: bool,
    },

    /// User ran `/compare` (Gate against another model on their own task)
    /// with these arguments, as typed
    Compare {
        /// Agent the chat showed (hex id)
        agent_id: String,
        /// Everything after `/compare`
        args: String,
    },

    /// The BENCH tab asked for something
    Bench {
        /// Agent it asks for (hex id): the one a new benchmark starts
        /// from, or whose chat shows a run's diff
        agent_id: String,
        request: BenchRequest,
    },
    /// The LOG tab asked for something
    Log {
        /// Agent the chat showed (hex id)
        agent_id: String,
        request: LogRequest,
    },
    /// The REPO tab asked for something
    Repo {
        /// Agent whose repo the tab shows (hex id)
        agent_id: String,
        request: crate::repo::RepoRequest,
    },
    /// Move an agent between this machine and its own cloud machine (the
    /// footer switch, `/cloud`, `/local`)
    SetPlacement {
        /// Agent the chat showed (hex id)
        agent_id: String,
        placement: crate::host::PlacementView,
    },
    /// A HOST tab button or `/cloud pull|sleep|wake`
    HostAction {
        /// Agent the chat showed (hex id)
        agent_id: String,
        action: crate::host::HostAction,
    },
    /// `/cloud setup`: put a boxd API key in `AURA_HOME/.env`
    CloudSetup,
    /// `/cloud machines` and `/cloud destroy-machine <name>`
    CloudMachines(crate::host::CloudMachinesRequest),
    /// A channel's project: its folder probed, or its repository renamed
    ChannelProject(super::ChannelProjectEvent),
    /// User made a channel
    CreateChannel {
        /// Short unique name it is addressed by, such as `release`
        slug: String,
        title: String,
        description: String,
        /// Project its agents work in (`None`: no project)
        project_id: Option<String>,
        working_folder: Option<PathBuf>,
        /// Where the members it starts run
        placement: crate::host::PlacementView,
        /// The branch its merge queue lands on (`None`: detect it)
        target_branch: Option<String>,
        repo: super::ChannelRepoSetup,
    },
    /// User opened a channel (channel id)
    OpenChannel(String),
    /// User left the channel that was open
    CloseChannel,
    /// The user asked something of an integration in the Integrations
    /// panel; `Refresh` with any id asks for the whole list again
    Integration {
        /// Integration id
        id: String,
        /// What was asked
        action: crate::events::IntegrationAction,
    },
    /// The user asked something of the vault on the VAULT screen
    Vault(crate::events::VaultAction),
    /// `/github`; see [`crate::events::GithubAction`]
    Github(crate::events::GithubAction),
    /// The QUEUE tab of a channel reached its end with older merges not
    /// shown: send it another page of them
    LoadOlderMerges { channel_id: String },
    /// Channel `channel_id`'s runner panel, or its merge `entry` in full,
    /// opened (`on`) or closed: send the shown runs' output while open
    WatchMergeRunner {
        channel_id: String,
        on: bool,
        entry: Option<String>,
    },
    /// Resolve a recorded GitHub object for an explicit external click.
    ResolveQueuePage(String),
    /// Query or change where this channel's repository lands merges.
    SwitchMergeRunner {
        /// Channel whose checkout identifies the repository
        channel_id: String,
        /// Cloud (`true`), local (`false`), or status only (`None`)
        requested: Option<bool>,
        /// Stop the merge landing here now (it waits again, uncharged)
        #[serde(default)]
        stop_running: bool,
    },
    /// A queue action on an entry (requeue, cancel, prioritize or unpark)
    /// or the queue itself (hold, resume or clear history).
    QueueAction {
        channel_id: String,
        /// The action
        action: String,
        /// The entry it changes
        id: Option<String>,
    },
    /// User edited a channel: slug, title, description and project
    UpdateChannel {
        channel_id: String,
        /// New slug; the session refuses one another channel has or had
        slug: String,
        /// New title
        title: String,
        /// New description
        description: String,
        /// Project its agents work in; the edit form always sends the full
        /// state, so `None` clears the project
        project_id: Option<String>,
        working_folder: Option<PathBuf>,
        /// Where the members it starts from now on run; members it has stay where they are
        placement: crate::host::PlacementView,
        /// The branch its merge queue lands on; `None` clears it
        target_branch: Option<String>,
    },
    /// User archived a channel (channel id)
    ArchiveChannel(String),
    /// `/plan` in a channel's chat: `text` goes to the coordinator for a
    /// plan the user reviews; empty starts a planner member instead.
    PlanInChannel {
        /// Coordinator whose chat it was typed in (hex id)
        agent_id: String,
        text: String,
        /// Attachments; `text` holds an `[image N]` or `[file N]` chip each
        attachments: Vec<Attachment>,
    },
    /// The user's answer to a plan waiting for review in a channel
    ReviewPlan(crate::events::PlanReviewAnswer),
    /// Something about workflows; see [`crate::events::WorkflowRequest`]
    WorkflowRequest(crate::events::WorkflowRequest),
    /// The release feed; see [`crate::events::ReleaseFeedRequest`]
    ReleaseFeed(crate::events::ReleaseFeedRequest),
    /// The Notes app; see [`crate::events::NotesRequest`]
    Notes(crate::events::NotesRequest),
    /// Profile's Billing; see [`crate::events::BillingRequest`]
    Billing(crate::events::BillingRequest),
    /// A working agent's status line is longer than its row. Ask the title
    /// model for a shorter one for this step.
    CondenseNow(crate::events::CondenseRequest),
    /// A TERMINAL tab's shell; see [`crate::events::TerminalRequest`]
    Terminal(crate::events::TerminalRequest),
}
