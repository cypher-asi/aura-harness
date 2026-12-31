//! What sits under the pointer: hover targets, chat hits and project rows.

use super::*;

/// Clickable item under the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HoverTarget {
    /// A label in the agents tab bar.
    AgentTab(AgentsTab),
    /// A label in the chat panel's tab bar.
    ChatTab(ChatTab),
    /// The close button of the view over the chat panel.
    CloseDetail,
    /// A copy button, lit apart from the heading or row it is drawn on.
    CopyButton(CopyKey),
    /// The button that expands the chat panel or restores it.
    ExpandChat,
    /// The stop button in the input box, shown while a turn runs.
    StopTurn,
    /// The context ring at the right end of the footer, or the card of
    /// what fills the context above it, which shows while the pointer is
    /// on either.
    ContextRing,
    /// The current subscription usage and its hover card.
    PlanRing,
    /// The placement switch at the right end of the footer, before the
    /// context ring.
    PlacementSwitch,
    /// The approval level's button at the left of the footer, which
    /// opens its dropdown.
    ApprovalButton,
    /// The model's name in the footer, which opens the model picker.
    ModelButton,
    /// A row in the projects list, including the search row's "+".
    ProjectRow(usize),
    /// The "+" at the right end of a project's row in the projects list.
    AddToProject(usize),
    /// The archive button left of the time on an agent's row in the
    /// projects list, shown while the row is hovered.
    ArchiveAgent(usize),
    /// The search row at the top of the agents panel's list, away from
    /// its "+".
    ListSearch,
    /// A row in the roster, including the search row's "+".
    DefinitionRow(usize),
    /// A programmed agent's instance in the roster, by its index among
    /// the instances.
    InstanceRow(usize),
    /// A selectable row of the CHANNELS tab: a channel or the search row's "+".
    ChannelRow(usize),
    /// The count of agents at work at the right end of a CHANNELS row,
    /// by the row's index: the card of those agents shows while the
    /// pointer is on it, and the row lights as under the pointer.
    ChannelActive(usize),
    /// A row of BENCH's list, by its index in `App::bench_rows`: a
    /// benchmark, one of its agents, or the search row's "+".
    BenchRow(usize),
    /// A member row of an open channel's MEMBERS side tab.
    ChannelMemberRow(usize),
    /// A hosted member's RunPod chip, showing its GPU on hover.
    ChannelMemberChip(usize),
    /// A row of an open channel's SWARM tab, by its index in its rows
    SwarmRow(usize),
    /// A chip of SWARM's strip: the view it shows
    SwarmView(SwarmView),
    /// A slot of SWARM's graph, by its index in the layout's slots
    SwarmSlot(usize),
    /// The code of a listed member at the right end of its first MEMBERS
    /// row, by the member's index: the card of that member shows and the
    /// code is underlined while the pointer is on it, a click opens that
    /// card as a modal over the chat, and the row lights as under the
    /// pointer.
    ChannelMemberCode(usize),
    /// A row of a channel's HISTORY side tab, a day heading or an item,
    /// by its row in the list
    ChannelHistoryRow(usize),
    /// The name of a landed merge on a channel's HISTORY tab, by its row
    /// in the list: underlined as a link while the pointer is on it, the
    /// merge's hover card shows (`renderer::merge_card`), and the row
    /// lights as under the pointer. A click does what the row's does.
    ChannelHistoryMerge(usize),
    /// A link of a channel's QUEUE tab: a branch, PR, agent or action
    ChannelQueueLink(QueueLink),
    /// An entry of a channel's QUEUE tab, on any of its rows
    ChannelQueueRow(usize),
    /// A day heading of a channel's QUEUE tab, by its row in the list
    ChannelQueueDay(usize),
    /// A section heading of a channel's INFO tab
    ChannelInfoHeading(InfoSection),
    /// The link to the project's repo on a channel's INFO tab
    ChannelInfoRepoLink,
    /// The arrow at the right end of that link's row, which opens it too
    ChannelInfoRepoArrow,
    /// Edit the channel project's canonical GitHub name
    ChannelInfoRepoEdit,
    /// A time of a channel's QUEUE tab, by its place among them
    ChannelQueueTime(usize),
    /// A link of the merge over the chat, by its place among them
    MergeEntryLink(usize),
    /// A time of the merge over the chat, by its place among them
    MergeEntryTime(usize),
    /// A row in the Archive.
    ArchivedRow(usize),
    /// A day heading of the Archive, by its row in the list
    ArchiveDay(usize),
    /// A row of the INTEGRATIONS list.
    IntegrationRow(usize),
    /// A workflow's two rows in WORKFLOWS, or the search row's "+" at the
    /// list's length
    WorkflowRow(usize),
    /// A tab of an open workflow's panel
    WorkflowTab(WorkflowTab),
    /// A run of an open workflow's HISTORY, by its place among the runs
    WorkflowRun(usize),
    /// A link or button of an open workflow's panel, by its place among
    /// the panel's links
    WorkflowLink(usize),
    /// A row in the sandbox tree.
    SandboxRow(usize),
    /// A row in the Record panel.
    RecordRow(usize),
    /// A label in the Record panel's tab bar.
    RecordTab(RecordsTab),
    /// A row in the Record panel's MEMBERS tab.
    MemberRow(usize),
    /// A row in the Record panel's INBOX tab.
    InboxRow(usize),
    /// A memory in the Record panel's MEMORY tab.
    MemoryRow(usize),
    /// The `← MEMORY` row of a memory's history, which goes back to the
    /// list.
    MemoryBack,
    /// A label or icon in the side panel's tab bar.
    SideTab(SidePanelTab),
    /// The `*` button at the right end of the side panel's tab bar.
    SideScope,
    /// The button right of it that maximizes the side panel or restores
    /// it.
    ExpandSide,
    /// The hamburger button at the right end of the header row, which
    /// hides the right column or shows it again.
    SideToggle,
    /// A row in the Processes tab.
    ProcessRow(usize),
    /// A button of the HOST tab, by its place among them.
    HostButton(usize),
    /// A preview link of the HOST tab, by its place among them.
    HostLink(usize),
    /// A row in the Trace tab.
    TraceRow(usize),
    /// A row in the Tasks tab.
    TaskRow(usize),
    /// A filter at the top of the REPO tab.
    RepoFilter(repo_tab::RepoFilter),
    /// A row in the REPO tab.
    RepoRow(usize),
    /// A chat row that expands or collapses agent activity.
    Activity(ToggleTarget),
    /// An image thumbnail in the chat: message id, which of its images.
    ChatImage(u64, usize),
    /// A thumbnail above the input, by its `[image N]` label.
    PendingImage(usize),
    /// The input's attach button
    AttachButton,
    /// The remove button of an attachment waiting in the input, by its
    /// kind and chip number.
    RemoveAttachment(crate::events::AttachmentKind, usize),
    /// The copy button of a code block in the chat, by the chat line of
    /// the block's top border.
    CopyCode(usize),
    /// A link in the chat, by its number (see [`LinkHit::link`]), so
    /// every row of a link that wraps lights up with the one pointed at.
    Link(usize),
}

/// What clicking an activity row in the chat expands or collapses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ToggleTarget {
    /// A group of steps, by the id of its first message
    Group(u64),
    /// One step, by message id
    Step(u64),
    /// The kernel records of a turn, by when its prompt was sent (Unix ms):
    /// it shows the first of them in the Kernel panel
    TurnRecords(u64),
    /// The `records for this turn` row under an open thinking step, by
    /// the step's message id: it lists the turn's records under it, or
    /// folds them
    StepRecords(u64),
    /// One record listed under a thinking step, by its seq: it shows the
    /// record in the Kernel panel
    Record(u64),
    /// The `show all thinking` / `hide thinking` row under the working
    /// line, by the running thought's block (`App::running_thought`)
    Thought(u64),
    /// The working line while a tool call runs, by the running call's
    /// block (`App::running_tool_fold`): it opens or folds the call
    RunningTool(u64),
    /// The `… more lines` row of a part of a message cut short, by
    /// message id
    More(u64, MoreSection),
    /// A plan card, any of its rows, by the id of its `create_plan`
    /// step's message: it opens the plan
    Plan(u64),
}

/// A thumbnail in the chat that opens its image when clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ImageHit {
    /// Chat line of the thumbnail's first row
    pub line: usize,
    /// Rows the thumbnail takes
    pub rows: usize,
    /// First column, counted from the chat text's left edge
    pub x: u16,
    /// Columns the thumbnail takes
    pub width: u16,
    /// Id of the message holding the image
    pub message: u64,
    /// Which of the message's images
    pub index: usize,
}

/// A copy button in the chat: in the top border of a code block, or on a
/// boot console's header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CodeCopyHit {
    /// Chat line of the button
    pub line: usize,
    /// First column of the button, counted from the chat text's left edge
    pub x: u16,
    /// Columns the button takes
    pub width: u16,
    /// What a click copies
    pub text: CopyText,
}

/// What a chat copy button copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CopyText {
    /// The code as written in the message, shared with the line cache so
    /// handing hits out each frame does not copy it
    Code(std::sync::Arc<str>),
    /// The boot console with this id, its whole log read when clicked, as
    /// a live one is drawn every frame
    BootLog(String),
}

/// One row of a link in the chat's text. A link that wraps is a piece
/// per row, all with the same `link` and `url`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LinkHit {
    /// Chat line of the piece
    pub line: usize,
    /// First column of the piece, counted from the chat text's left edge
    pub x: u16,
    /// Columns the piece takes
    pub width: u16,
    /// Which link the piece is part of, numbered from 0 in the order the
    /// links are drawn
    pub link: usize,
    /// Where the link goes, shared by its pieces and the line cache
    pub url: std::sync::Arc<str>,
}

impl LinkHit {
    /// The piece `rows` further down and `columns` further right, its
    /// link numbered after the first `links`: where it falls once the
    /// lines it is on are put after others or behind a prompt.
    pub(crate) fn moved(self, (rows, columns, links): (usize, u16, usize)) -> Self {
        Self {
            line: self.line + rows,
            x: self.x.saturating_add(columns),
            link: self.link + links,
            ..self
        }
    }

    /// How many numbers the links of `hits` take, so links put after
    /// them are numbered on from there.
    pub(crate) fn numbers(hits: &[Self]) -> usize {
        hits.iter().map(|hit| hit.link + 1).max().unwrap_or(0)
    }
}

/// A chat row that expands or collapses `target` when clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ToggleRow {
    /// Chat line of the row
    pub line: usize,
    /// What the row toggles
    pub target: ToggleTarget,
    /// Whether `target` is shown open
    pub open: bool,
}

impl HoverTarget {
    /// The hover target of `button` on projects-list row `index`.
    pub(crate) const fn agent_button(button: AgentButton, index: usize) -> Self {
        match button {
            AgentButton::Archive => Self::ArchiveAgent(index),
        }
    }
}

/// One row of the projects list. A project is its own row; its first
/// agent, and any agents that agent spawned, hang underneath while the
/// project is expanded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProjectListRow {
    /// Foldable header. `root` is the index of the project's first agent.
    Project { root: usize, expanded: bool },
    /// Header of a project with every agent archived, which stays listed
    /// until it is removed. `project` is its index in
    /// [`App::projects`].
    EmptyProject { project: usize },
    /// An agent under a project.
    Agent { index: usize },
    /// The the search row's "+" row.
    NewProject,
}
