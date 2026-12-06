//! Application state machine for the terminal UI.
//!
//! Manages the overall application state, conversation history,
//! panels (Chat, Record and Sandbox), and coordinates between input handling and rendering.

mod account;
mod agent_switch;
mod agent_views;
mod appearance;
mod approval;
mod apps;
mod areas;
pub(crate) mod bench_progress;
pub(crate) mod channel_form;
mod chat_tabs;
mod chat_waiting;
mod commands;
pub(crate) mod form_modal;
mod slash;
pub(crate) use slash::plan_ranges;
mod context_menu;
pub(crate) mod days;
mod dropdown;
pub mod file_view;
pub mod flow;
mod fold_controls;
pub mod swarm;
pub use fold_controls::{FoldControl, FoldExtent, FoldKey, FoldRow};
pub mod folder_picker;
mod frame_notes;
#[doc(hidden)]
pub use frame_notes::{FrameNotes, LayoutNotes};
mod host_chat;
pub(crate) use host_chat::{Composing, HandOver, HandedTail};
mod host_chrome;
mod host_tab;
mod hosted_canvas;
pub(crate) use aura_ui::format;
pub use hosted_canvas::HostedCanvas;
pub mod graph;
pub mod hud;
pub(crate) use crate::components::image_preview;
pub mod images;
mod inbox;
mod input_editor;
mod input_pointer;
pub(crate) use input_pointer::cells::InputCells;
pub use input_pointer::InputDragPoint;
mod input_select;
mod input_state;
mod intake;
mod kernel_link;
mod keys;
mod last_selection;
mod line_edit;
mod line_field;
pub(crate) use line_field::{FieldCells, FieldId};
mod line_select;
pub use line_select::clicks::{ClickCounter, DOUBLE_CLICK};
mod list_bands;
pub(crate) mod list_search;
mod list_state;
mod members;
mod memory;
pub mod mentions;
mod modal;
mod model_button;
mod model_picker;
mod mouse;
mod notifications;
mod now_line;
mod overlay;
mod panel_input;
mod panel_layout;
mod panes;
pub(crate) mod paste;
mod paste_routes;
mod pending;
mod plan_bar;
mod plan_card;
mod plan_doc;
mod plan_review;
pub(crate) use plan_review::ReviewAction;
pub mod plans;
mod pointer_look;
mod policies;
mod power;
mod processes;
mod profile;
mod project_drag;
mod project_list;
mod prose;
pub(crate) mod queue_panel;
mod record_list;
mod remote_files;
pub(crate) mod reorder;
pub(crate) mod repo_tab;
pub mod run_log;
pub mod tasks;
pub use aura_ui::sandbox;
pub(crate) mod agent_links;
mod chat_hits;
mod chat_jump;
pub(crate) mod chat_links;
mod chat_view;
mod context_panel;
mod copy_buttons;
mod dock_scroll;
mod dock_selection;
pub(crate) use copy_buttons::{CopyKey, CopySpot};
pub(crate) use dock_scroll::{DockList, DockView};
mod detail;
mod detail_state;
mod drag_scroll;
pub(crate) mod file_links;
mod files_tree;
pub(crate) mod help_text;
mod hit_targets;
mod init;
mod input_slot;
mod panel_areas;
mod redraw;
mod running_thought;
mod runway;
pub(crate) use runway::{least_runway, ChatFit};
mod scroll;
pub(crate) mod scrollbar;
mod selection;
mod selection_state;
mod session;
mod settings;
pub(crate) mod shell;
pub(crate) mod shell_input;
mod shell_prompt;
mod side_column;
mod side_panel;
mod side_scope;
mod slash_menu;
mod smooth;
mod status;
mod switching;
pub mod tab_bar;
mod tab_swipe;
mod ticks;
pub(crate) mod todo_drawer;
pub(crate) use chat_waiting::{ChatWaiting, LOADING};
#[cfg(test)]
pub(crate) use chat_waiting::{EMPTY_CHAT, LOADING_HISTORY, RECONNECTING, RESTORING, STARTING};
pub use images::attach::ATTACH_PROMPT;
#[cfg(test)]
pub(crate) use todo_drawer::TODO_PAGE;
pub(crate) use todo_drawer::{merge_is_open, TodoAgent, TodoHit};
pub use workflow::{
    HostedWorkflow, NodeField, OpenWorkflow, PanelLink, WebhookSecret, WorkflowGraph,
    WorkflowPanel, WorkflowTab,
};
mod tool_view;
pub mod trace_feed;
mod trace_json;
mod turn;
mod view_state;
pub mod vim;
mod wheel_gesture;
mod wheel_views;
pub(crate) mod workflow;

#[cfg(test)]
mod detail_tests;
#[cfg(test)]
mod queue_panel_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_support;

use crate::{
    alerts::AlertSettings,
    components::{quiet_for, Activity, Message, MoreSection, ShellRun, ToolStep},
    events::{
        AgentDefinitionSummary, AgentSummary, ChannelPostView, ModelOptionView, PlanView,
        ProcessSummary, RecordSummary, UiCommand, UiEvent,
    },
    renderer::{ChatLineCache, GroupState},
};
use account::Account;
use agent_switch::AgentSwitch;
pub use approval::PendingApproval;
pub(crate) use apps::workflows::WORKFLOW_ROWS;
pub(crate) use apps::HistoryKind;
#[cfg(test)]
pub(crate) use apps::LandedMerge;
pub(crate) use apps::{
    channel_member_label, entry_actions, queue_line_of, queue_row_lines, ChannelRow,
    ChannelWelcome, DayList, EntryAction, HistoryItem, InfoRepoSpot, InfoSection, MemberCardSpot,
    QueueLink, BENCH_ROWS, CHANNEL_MEMBER_ROWS, CLEAR_HISTORY, HISTORY_ROWS, LIVE_RUN_SCHEME,
    QUEUE_ROWS,
};
pub use apps::{
    AgentsTab, ArchiveRow, BenchAgent, BenchMode, BenchRow, BenchState, FormField, WorkChoice,
    AUTO_CLASSIFIER, BY_DIFFICULTY, DEFAULT_AGAINST, DIFFICULTIES,
};
pub(crate) use apps::{EntryPanel, OutputRows, RosterRow, RowsKey, RunnerPanel};
pub(crate) use chat_links::is_openable_url;
pub use chat_tabs::ChatTab;
use chat_view::ChatView;
pub(crate) use context_menu::{ContextMenu, MenuTarget, SubmenuEntry};
pub use context_menu::{WorkspaceMove, WorkspaceTarget};
pub use context_panel::ContextIndicator;
pub use detail::DetailView;
use detail_state::DetailState;
pub(crate) use dropdown::approval_label;
use file_view::FileView;
pub(crate) use hit_targets::{
    CodeCopyHit, CopyText, HoverTarget, ImageHit, LinkHit, ProjectListRow, ToggleRow, ToggleTarget,
};
use host_chrome::HostChrome;
pub(crate) use host_tab::padded_button;
pub use host_tab::{switch_label, switch_rect, SWITCH_GAP};
use hud::Hud;
pub use inbox::{InboxRow, ThreadView};
pub use input_slot::InputSlot;
use input_state::InputState;
use kernel_link::KernelLink;
pub use last_selection::{ChannelGroup, LastSelection, ProjectPick, SELECTION_FILE};
pub use list_bands::{ListBand, ListPitch};
use list_state::ListState;
pub use members::{MemberRow, RecordsTab};
pub use memory::MEMORY_ROWS;
pub use modal::{Dialog, ModalKind};
pub use model_picker::{ModelPicker, ModelTab, PickerLayout, PickerTarget};
pub use notifications::NoticeLift;
use notifications::Notifications;
pub use now_line::TextSlide;
pub(crate) use now_line::{offset_of, phase, MemberLine, Phase, Shows, FADE_STEPS};
pub use overlay::Overlay;
pub use panel_areas::PanelAreas;
use panel_areas::{contains, tab_at};
pub(crate) use panel_areas::{follow_selection, InputRows, InputView};
use panel_layout::PanelLayout;
pub use panes::{Pane, PaneChrome, PaneSplits, PaneTab, TitleStyle};
use pending::Pending;
pub(crate) use plan_doc::{Fact, FactTone, PlanDoc, PlanFacts};
pub use power::PowerExit;
pub(crate) use power::{PowerItem, PowerStage};
pub use processes::SidePanelTab;
use project_list::ProjectList;
pub(crate) use prose::{clear_terminal_marks, content_runs_in};
pub use prose::{ContentRun, ProseMeasure, ProseRow};
use ratatui::{buffer::Buffer, layout::Rect};
use record_list::RecordList;
use sandbox::{SandboxEntryKind, SandboxTree};
pub use selection::Selection;
use selection_state::SelectionState;
pub use settings::SettingsArea;
pub use shell::{DockCell, ShellApp};
use side_panel::SidePanel;
pub use side_scope::SideScope;
pub use smooth::ChatScroll;
use std::collections::VecDeque;
use std::time::{Duration, Instant};
pub use swarm::view::SwarmView;
use ticks::Ticks;
use tokio::sync::mpsc;
pub(crate) use workflow::RUN_ROWS;

/// Maximum number of messages to keep in history. Every tool call, thinking
/// block and policy line counts as one.
const MAX_MESSAGES: usize = 2000;

/// Terminal width given to commands run before the chat is first drawn.
const DEFAULT_COMMAND_COLUMNS: u16 = 80;

/// Narrowest terminal a command is given.
const MIN_COMMAND_COLUMNS: u16 = 20;

// Maximum number of records to keep in the list, shared with the loader.
use crate::events::MAX_RECORDS;

/// Time between steps of the chat scrolling under a selection dragged
/// past its top or bottom.
const SELECTION_SCROLL_EVERY: Duration = Duration::from_millis(40);

/// Most rows the chat scrolls in one step under a dragged selection; it
/// scrolls a row per row the pointer is past the edge, up to this.
const SELECTION_SCROLL_MOST: u16 = 8;

/// Application state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppState {
    /// Ready for input
    #[default]
    Idle,
    /// Processing a request (model thinking)
    Processing,
    /// Waiting for user approval
    AwaitingApproval,
    /// Displaying help
    ShowingHelp,
    /// Login flow: waiting for email
    LoginEmail,
    /// Login flow: waiting for password
    LoginPassword,
    /// Plan link flow: waiting for the pasted sign-in code
    LinkCode,
    /// The Integrations panel asked for a key or a setting's value
    IntegrationInput,
    /// The WORKFLOWS app asked for a name, or whether to delete one
    WorkflowInput,
    /// The input asks for the path of a file to attach
    AttachPath,
    /// Model selector overlay is open
    SelectingModel,
    /// Folder browser for a new project is open
    SelectingFolder,
    /// A project's details are shown over the screen
    ShowingProjectInfo,
    /// Showing what fills the context window
    ShowingContext,
    /// The image viewer is open over the screen
    ShowingImage,
    /// A dialog that makes or changes something is open: a channel, a
    /// project, a permanent agent, a workflow or a vault secret
    Form,
    /// A plan the chat's plan card opened is shown over the screen
    ShowingPlan,
    /// A QUEUE entry's details are shown over the screen
    ShowingMergeEntry,
}

/// Main application struct managing UI state.
#[derive(Default)]
pub struct App {
    /// What the chat is doing: idle, at work, waiting on an approval, or
    /// asking for a sign-in on the input line. A dialog open over it is
    /// kept apart, in `modals`, so a turn moving on leaves the dialog be.
    pub(super) chat_state: AppState,
    /// The dialog open over the screen, under an approval or not, where
    /// the modal on top was drawn, and the help dialog's scroll
    pub(super) modals: modal::ModalLayer,
    /// Conversation messages
    pub(super) messages: VecDeque<Message>,
    /// The input box: its text, cursor, histories, menus, images and
    /// scroll
    pub(super) input: InputState,
    /// Current status message
    pub(super) status: String,
    /// Things waiting on the user or the host: approvals, confirmations
    /// and requests not yet taken
    pub(super) pending: Pending,
    /// Chat lines below the bottom of the chat view (0 = following the end)
    pub(super) scroll_offset: usize,
    /// The chat as last drawn: rendered lines, rows, images and buttons
    pub(super) chat: ChatView,
    /// The channels to and from the kernel
    pub(super) link: KernelLink,
    /// The corner notification and its timer
    pub(super) notifications: Notifications,
    /// Which panels are shown, and which fill the room of the others
    pub(super) panels: PanelLayout,
    /// File tree of the active agent's sandbox
    pub(super) sandbox: SandboxTree,
    /// Animation, redraw and alert bookkeeping kept from tick to tick
    pub(super) ticks: Ticks,
    /// Kernel records list, its selection, scroll and tab
    pub(super) records: RecordList,
    /// The agents of the run of the agent on screen, for the MEMBERS tab
    pub(super) members: members::Members,
    /// The threads of mail between agents, for the INBOX tab
    pub(super) inbox: inbox::Inbox,
    pub(super) memory: memory::MemoryTab,
    /// Record or file shown over the chat panel, and its scroll
    pub(super) detail: DetailState,
    /// List of agents in the swarm
    pub(super) agents: Vec<AgentSummary>,
    /// The projects list: projects, highlight, scroll, folds and drags
    pub(super) project_list: ProjectList,
    /// Currently active agent ID
    pub(super) active_agent_id: String,
    /// Switching which agent is on screen
    pub(super) switching: AgentSwitch,
    /// The signed-in user, plans and models
    pub(super) account: Account,
    /// Screen areas from the last frame, for mouse hit-testing
    pub(super) areas: PanelAreas,
    /// What the front end draws or decides itself
    pub(super) host: HostChrome,
    /// Day or night and the panels' borders, and whether the user changed
    /// them since the front end last looked
    appearance: appearance::AppearanceState,
    /// Clickable item under the mouse pointer
    hover: Option<HoverTarget>,
    /// `[user@host dir]$ ` shown before the input line at the terminal prompt
    pub(super) shell_prompt: String,
    /// Whether the chat panel's TERMINAL tab is open (`$` opens it): the
    /// panel shows the session's shell commands, and Enter runs the line
    /// as one
    pub(super) terminal_mode: bool,
    /// Text selected with the mouse, the chat scrollbar's grab and what
    /// waits to be copied
    pub(super) select: SelectionState,
    /// Which list the agents panel shows
    pub(super) agents_tab: AgentsTab,
    /// What is typed in each list's search row, and which one keys go to
    pub(super) searches: list_search::Searches,
    /// What each agent app showed, put back when it comes to the front
    apps: apps::AppMemory,
    /// Channels, and the one open in the CHANNELS tab
    pub(super) channels: apps::ChannelState,
    /// Permanent agents, the highlighted row in the roster (one past the
    /// last agent is the search row's "+") and its first visible row
    pub(super) definitions: ListState<AgentDefinitionSummary>,
    /// The programmed agents' running instances (`apps::programmed`)
    pub(super) programmed: Vec<crate::events::ProgrammedInstance>,
    /// Archived agents, each followed by the agents under it; the
    /// highlighted one, and the first visible row of the Archive
    pub(super) archived: ListState<AgentSummary>,
    /// The dialog that makes or changes something, while it is open
    pub(super) form: Option<form_modal::OpenForm>,
    /// The single-line fields drawn, and a press dragged on one
    pub(super) text_fields: line_field::TextFields,
    /// The workflow open on screen, its canvas and its runs
    pub(super) workflow: Option<workflow::OpenWorkflow>,
    /// Menu a right click opened on the projects list
    pub(super) context_menu: Option<context_menu::ContextMenu>,
    /// The popups drawn over the last frame and what they hid
    overlay: overlay::Overlay,
    /// The power menu and the stop it started
    pub(super) power: power::PowerMenu,
    /// Usage, todos and jobs of the agent on screen
    pub(super) hud: Hud,
    /// The context ring at the right end of the footer, when a front end
    /// draws it itself
    context_indicator: Option<context_panel::ContextIndicator>,
    /// The card of what fills the context, above the ring
    context_card: context_panel::ContextCard,
    /// The queued-messages panel above the input
    pub(super) queue_panel: queue_panel::QueuePanel,
    /// The benchmark progress panel above the input
    pub(super) bench_panel: bench_progress::BenchPanel,
    /// The plan bar under the Chat body
    pub(super) plan_bar: plan_bar::PlanBar,
    /// Plans waiting for the user's review, by channel
    pub(super) plan_reviews: plan_review::PlanReviews,
    /// The to-do drawer under the Chat body
    pub(super) todo_drawer: todo_drawer::TodoDrawer,
    /// The panel below the Record panel: its tab, scope, processes and
    /// scroll positions
    pub(super) side: SidePanel,
    /// Run graph shown by `/graph`
    pub(super) graph: graph::GraphState,
    pub(super) trace_feed: trace_feed::TraceFeed,
    /// Plans and tasks of the TASKS tab
    pub(super) task_list: tasks::TaskList,
    /// The REPO tab's view, filter and rows
    pub(super) repo: repo_tab::RepoTab,
    /// Flow between agents shown by the chat panel's GRAPH tab
    pub(super) flow: flow::FlowState,
    /// The open channel's swarm, shown by the chat panel's SWARM tab
    pub(super) swarm: swarm::SwarmState,
    /// Benchmarks, and the one shown in the BENCH tab
    pub(super) bench: BenchState,
    /// The Integrations panel's list
    pub(super) integrations: apps::integrations::IntegrationsState,
    pub(super) workflows: apps::workflows::WorkflowsState,
    /// Run log shown by the chat panel's LOG tab
    pub(super) log: run_log::LogState,
    /// What working members are doing, and the swipes between those lines
    now: now_line::NowState,
    /// The accents of the panels' tab bars, swiping between tabs
    tab_swipes: tab_swipe::TabSwipes,
    /// The app in front (Home, Profile or Settings) and the dock
    pub(super) shell: shell::ShellState,
    /// What the Settings app holds itself
    pub(super) settings: settings::SettingsState,
}

/// The button at the right end of a project's row, which adds an agent
/// to the project when clicked: the design system's small `+` button,
/// flush with the border, its padding the row's inset. The renderer
/// draws it and the pointer finds it by its width, so the two agree.
pub(crate) const fn project_add_button() -> crate::components::Button {
    use crate::components::{Button, ButtonContent};
    Button::new(
        ButtonContent::Icon(crate::Icon::Add),
        crate::design::ButtonSize::Small,
    )
}

pub(crate) use crate::components::{agent_button_at, AgentButton, AgentRowEnd};

/// Type of notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationType {
    /// Success notification
    Success,
    /// Warning notification
    Warning,
    /// Error notification
    Error,
}
