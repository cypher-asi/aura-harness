//! The menu a right click opens on a project or an agent in the projects
//! list, or on an agent in the Archive. Its items are the list's own
//! actions (add an agent, project info, fold, archive, remove, unarchive),
//! gathered where the pointer is.
//!
//! Every right-click menu is this one menu, drawn, placed and hit-tested
//! by the standard menu component (`components::menu`), so they all look
//! and behave the same. A new menu adds a [`MenuTarget`] and its
//! [`MenuItem`]s here; it never draws a box of its own.
//!
//! The menu keeps the ids of what it was opened on, not list positions, so
//! the list may change under it. A click on an item or Enter runs it; Esc,
//! any other key or a click elsewhere closes it.
//!
//! When the host has workspaces (the desktop's tabs, see
//! [`App::set_workspaces`](super::App::set_workspaces)), projects and agents also get "Move to
//! workspace", whose submenu lists the other workspaces and a new one.
//! A new one is left out for the only project listed, which has a
//! workspace of its own already, and the item itself when that leaves
//! nothing to pick.
//! Picking one queues a [`WorkspaceMove`] for the host to take with
//! [`App::take_workspace_move`](super::App::take_workspace_move); the session hears nothing of it, since
//! workspaces are the host's alone. An agent moves with its whole project,
//! because a workspace holds projects, not single agents.
//!
//! On the CHANNELS tab the menu opens on a channel row of the list, or
//! anywhere in the open channel's INFO side tab, and offers "Edit
//! channel…", which opens the channel form on it (title, description and
//! project), "Move to group" and "Remove from group", and "Archive
//! channel…", which asks for `y` first. A group heading and the list's
//! empty part have menus of their own (see `groups.rs`).
//!
//! On INTEGRATIONS a click or a right click on a row opens the
//! integration's menu: "Connect", "Settings", whose submenu lists its
//! settings, "Test" and "Disconnect", each only where it applies (see
//! `apps/integrations.rs`).
//!
//! A right click on text opens the text menu (see `text.rs`): Cut, Copy,
//! Paste and Select all in the input box, Reply (on a message, see
//! `app/reply/`) and Copy in the chat, each enabled only where it applies
//! ([`ContextMenu::disabled`]).
//!
//! A to-do of the drawer under the chat, or a queued message, has Edit
//! and Delete instead, after Copy while text is selected (see `dock.rs`).
//!
//! The panels take no keys, so what a list's rows do beyond a click is
//! in their menu too: a workflow's, a permanent agent's, BENCH's, a
//! member's, an INBOX thread's, a process's, a REPO row's, a TASKS row's
//! and a TRACE step's (see `lists.rs`). A QUEUE entry's is its actions
//! (run next, cancel, queue again, let run), then Open agent and Open PR
//! page (see `apps/channels/queue_menu.rs`).
//!
//! An agent's menu opens on a member's row in a channel's MEMBERS, on an
//! agent's code or avatar in the chat, and on the bar over an agent's
//! chat: Open chat, Stop, Archive or Unarchive, and its own cloud
//! machine's commands, each only where it applies (see `agent/`).
//!
//! On an open workflow's canvas a right click opens the canvas's menu:
//! "Add agent" on the empty canvas, Edit, Duplicate, Disconnect and
//! Delete on a node, Delete on an edge (see `app/workflow/menu.rs`).
//!
//! A left click on the footer's placement switch opens the agent's
//! placement menu: "Run on this machine" and "Run in the cloud", the
//! current one marked (see `host_tab/menu.rs`).
//!
//! A button that picks one of a few choices opens a dropdown, this menu
//! with a row a choice and the current one marked (see `dropdown.rs`):
//! the footer's approval level is one.

mod agent;
mod dock;
mod groups;
mod input;
mod lists;
mod open;
mod run;
mod text;
mod workspace;

use super::contains;
use super::dropdown::DropdownKind;
use super::tasks::TaskRow;
use super::EntryAction;
use crate::components::menu::{self, row_at};
use crate::components::Dropdown;
use crate::components::MenuStep;
pub(crate) use agent::AgentAction;
use crossterm::event::KeyCode;
pub(crate) use dock::DockRow;
pub(crate) use lists::RowMenu;
use ratatui::layout::{Position, Rect};
pub(crate) use text::TextTarget;

/// Where a project is to go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceTarget {
    /// The workspace at this index of the labels given to
    /// [`App::set_workspaces`](super::App::set_workspaces)
    Existing(usize),
    /// A workspace of its own, to be opened for it
    New,
}

/// A project the user asked to move to another workspace, from the
/// projects list's right-click menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceMove {
    /// Key of the project (see [`crate::events::AgentSummary::project_key`])
    pub project: String,
    /// Where it goes
    pub to: WorkspaceTarget,
}

/// The workspaces the host has, as it last told.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Workspaces {
    /// Each workspace's title, in order; may be empty
    labels: Vec<String>,
    /// Index of the workspace this UI is
    current: usize,
}

impl Workspaces {
    /// What the submenu offers: every other workspace, then a new one
    /// when `offer_new`. Nothing without workspaces, so a plain terminal
    /// has no such menu.
    fn targets(&self, offer_new: bool) -> Vec<WorkspaceTarget> {
        if self.labels.is_empty() {
            return Vec::new();
        }
        (0..self.labels.len())
            .filter(|&index| index != self.current)
            .map(WorkspaceTarget::Existing)
            .chain(offer_new.then_some(WorkspaceTarget::New))
            .collect()
    }
}

/// An entry of a submenu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SubmenuEntry {
    /// Where "Move to workspace" sends the project
    Workspace(WorkspaceTarget),
    /// A setting of the integration, by its key
    Setting(String),
    /// A channel group "Move to group" puts the channel in, by id
    Group(String),
    /// A new group for the channel, named in place once made
    NewGroup,
    /// An entry of a vault submenu
    Vault(crate::app::apps::vault::VaultPick),
    /// A permanent agent "Add agent" puts on the workflow canvas, by name
    Definition(String),
}

/// The list an item with a submenu opens beside the menu: workspaces for
/// "Move to workspace", an integration's settings for "Settings".
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Submenu {
    pub entries: Vec<SubmenuEntry>,
    /// Highlighted entry
    pub selected: usize,
    /// Where the submenu was drawn in the last frame
    pub area: Option<Rect>,
}

impl Submenu {
    fn entry_at(&self, column: u16, row: u16) -> Option<usize> {
        row_at(self.area, self.entries.len(), column, row)
    }

    fn covers(&self, column: u16, row: u16) -> bool {
        contains(self.area, column, row)
    }
}

/// The highlight after a navigation key in a list of `len` rows, wrapping
/// at the ends and passing over the rows `skip` says are disabled; `None`
/// for any other key.
fn step(selected: usize, len: usize, code: KeyCode, skip: impl Fn(usize) -> bool) -> Option<usize> {
    let step = match code {
        KeyCode::Up => MenuStep::Up,
        KeyCode::Down => MenuStep::Down,
        KeyCode::Home => MenuStep::First,
        KeyCode::End => MenuStep::Last,
        _ => return None,
    };
    Some(menu::step_over(selected, len, step, skip))
}

/// What lies under the pointer of an open menu.
#[derive(Debug, Clone, Copy)]
struct MenuHit {
    /// The submenu entry there
    entry: Option<usize>,
    /// The menu item there, unless the submenu covers it
    item: Option<usize>,
    /// Whether the menu or its submenu is drawn there
    covers: bool,
}

/// What the menu was opened on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MenuTarget {
    /// A project, by its key (see [`crate::events::AgentSummary::project_key`])
    Project(String),
    /// An agent, by id
    Agent(String),
    /// An agent in the Archive, by id. Kept apart from [`Self::Agent`]
    /// because archived agents are not in the projects list, so its
    /// items must not look the id up there.
    Archived(String),
    /// A channel, by id
    Channel(String),
    /// A group heading of CHANNELS, by the group's id
    ChannelGroup(String),
    /// The CHANNELS list itself, away from any channel or heading
    ChannelList,
    /// An integration, by id
    Integration(String),
    /// The vault, from the search row's "+"
    Vault,
    /// A vault entry, by name
    VaultEntry(String),
    /// A workflow of WORKFLOWS, by id
    Workflow(String),
    /// A permanent agent of AGENTS, by name
    Definition(String),
    /// A programmed agent's instance in AGENTS, by its code
    Instance(String),
    /// BENCH's list
    Bench,
    /// A member of the Kernel panel's MEMBERS tab, by agent id
    Member(String),
    /// A thread of the Kernel panel's INBOX tab, by id
    Thread(String),
    /// A process of the PROCESSES tab, by id
    Process(String),
    /// A row of the REPO tab, with its PR's page when it has one
    Repo(Option<String>),
    /// A row of the TASKS tab
    Task(TaskRow),
    /// An agent, by id, from a channel's MEMBERS or its chat (see `agent`)
    AgentActions(String),
    /// An entry of a channel's QUEUE tab, by the merge's id
    Merge(String),
    /// A step of the TRACE tab, by its run's id and its node's
    Step { run_id: String, node_id: String },
    /// The footer's placement switch of an agent, by id
    Placement(String),
    /// A button's dropdown, by what it sets (see `dropdown.rs`)
    Dropdown(DropdownKind),
    /// Text: the input box, or the chat (see `text.rs`)
    Text(TextTarget),
    /// A row docked under the chat, with what Copy copies (`dock.rs`)
    Dock {
        row: dock::DockRow,
        copy: Option<text::ChatCopy>,
    },
    /// The open workflow's canvas away from any node or edge, at the
    /// canvas cell clicked (see `app/workflow/menu.rs`)
    Canvas { at: (u16, u16) },
    /// A node of the open workflow's canvas, by id
    CanvasNode(String),
    /// An edge of the open workflow's canvas, by its two nodes' ids
    CanvasEdge { from: String, to: String },
}

/// An entry of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuItem {
    AddAgent,
    /// Opens the submenu of permanent agents to put on the canvas
    AddNode,
    Info,
    Fold,
    Open,
    Archive,
    /// Opens the submenu of workspaces
    MoveToWorkspace,
    RemoveProject,
    Restore,
    /// Opens the channel form on the channel
    EditChannel,
    ArchiveChannel,
    /// Opens the submenu of groups to put the channel in
    MoveToGroup,
    /// Takes the channel out of its group
    RemoveFromGroup,
    /// Makes a channel group and names it in place
    NewGroup,
    /// Removes the group; its channels stay, ungrouped
    RemoveGroup,
    /// Asks for the integration's key, or says how to sign in
    Connect,
    /// Opens the submenu of the integration's settings
    Settings,
    /// Runs the integration's health check
    Test,
    /// Removes the integration's stored key
    Disconnect,
    /// Asks for a new name
    Rename,
    Duplicate,
    /// Turns a workflow on or off
    Enable,
    RunNow,
    /// Asks before deleting
    Delete,
    /// Starts an instance of the permanent agent
    Start,
    /// Opens the permanent agent's file to edit
    Edit,
    /// Asks the session for the list again
    Reload,
    /// Cancels the running benchmark
    StopBench,
    /// Stops a programmed agent's instance
    Stop,
    /// Shows the agent that started the process
    OpenAgent,
    ShowLog,
    /// Asks before killing the process
    Kill,
    /// Opens the PR's page on GitHub
    OpenPage,
    OpenPlan,
    GoToTask,
    OpenInGraph,
    OpenChat,
    /// Opens NEW SECRET, as the vault's "+" does
    VaultAdd,
    /// Asks for an entry's new value
    VaultRotate,
    /// Opens the submenu of who may use an entry
    VaultAccess,
    /// Opens the submenu of how an entry reaches cloud machines
    VaultCloud,
    /// Shows the audit of an entry, or of the vault
    VaultAudit,
    /// Asks for the entry's name, then copies its value
    VaultCopy,
    /// Asks before replacing the vault key
    VaultRekey,
    /// Back to the integrations
    VaultBack,
    /// Moves the agent to this machine
    RunLocal,
    /// Moves the agent to a cloud machine
    RunCloud,
    /// Copies the selected text, then deletes it
    Cut,
    /// Copies the selected text
    Copy,
    /// Types the clipboard's text, over the selected text
    Paste,
    /// Selects all of the text
    SelectAll,
    /// Starts a reply to the chat message it opened on
    Reply,
    /// A dropdown's choice, by its index (see `dropdown.rs`)
    Choice(usize),
    /// Something done to a QUEUE entry by hand, read by its label
    QueueAction(EntryAction),
    /// Something done to an agent from its menu, read by its label
    AgentAction(AgentAction),
}

impl MenuItem {
    /// Whether the item opens a submenu rather than running.
    pub(crate) fn has_submenu(self) -> bool {
        matches!(
            self,
            Self::MoveToWorkspace
                | Self::AddNode
                | Self::Settings
                | Self::MoveToGroup
                | Self::VaultAccess
                | Self::VaultCloud
        )
    }
}

/// The open menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ContextMenu {
    pub target: MenuTarget,
    pub items: Vec<MenuItem>,
    /// The cell that was clicked; the menu opens below and right of it
    pub anchor: Position,
    /// Highlighted item
    pub selected: usize,
    /// Where the menu was drawn in the last frame
    pub area: Option<Rect>,
    /// The submenu of the highlighted item, while open
    pub submenu: Option<Submenu>,
    /// The items shown that do nothing here, such as Copy with nothing
    /// selected: drawn faint, passed over by the keys, run by nothing
    pub disabled: Vec<MenuItem>,
    /// A dropdown's choices, which its rows read, when it is one
    pub dropdown: Option<Dropdown>,
}

impl ContextMenu {
    pub(in crate::app) fn new(target: MenuTarget, items: Vec<MenuItem>, anchor: Position) -> Self {
        Self {
            target,
            items,
            anchor,
            selected: 0,
            area: None,
            submenu: None,
            disabled: Vec::new(),
            dropdown: None,
        }
    }

    /// The menu with `disabled` of its items shown but doing nothing, the
    /// first of the others highlighted.
    pub(in crate::app) fn with_disabled(mut self, disabled: Vec<MenuItem>) -> Self {
        self.selected = (self.items.iter())
            .position(|item| !disabled.contains(item))
            .unwrap_or(0);
        self.disabled = disabled;
        self
    }

    /// Whether `item` is shown but does nothing here.
    pub(crate) fn is_disabled(&self, item: MenuItem) -> bool {
        self.disabled.contains(&item)
    }

    /// Whether the item at `index` is disabled.
    fn item_disabled(&self, index: usize) -> bool {
        self.items
            .get(index)
            .is_some_and(|&item| self.is_disabled(item))
    }

    /// The item drawn at a screen cell, inside the menu's border.
    fn item_at(&self, column: u16, row: u16) -> Option<usize> {
        row_at(self.area, self.items.len(), column, row)
    }

    fn covers(&self, column: u16, row: u16) -> bool {
        contains(self.area, column, row)
    }

    /// Whether the menu or its submenu is drawn over a screen cell.
    fn covers_any(&self, column: u16, row: u16) -> bool {
        self.covers(column, row)
            || self
                .submenu
                .as_ref()
                .is_some_and(|submenu| submenu.covers(column, row))
    }

    /// What lies under a screen cell.
    fn hit(&self, column: u16, row: u16) -> MenuHit {
        let entry = self
            .submenu
            .as_ref()
            .and_then(|submenu| submenu.entry_at(column, row));
        // The submenu may be drawn over the menu, so where it is it takes
        // the pointer, border included: the item hidden under it is none.
        let in_submenu = self
            .submenu
            .as_ref()
            .is_some_and(|submenu| submenu.covers(column, row));
        let item = if in_submenu {
            None
        } else {
            self.item_at(column, row)
        };
        MenuHit {
            entry,
            item,
            covers: self.covers_any(column, row),
        }
    }

    fn highlights_submenu_item(&self) -> bool {
        self.items
            .get(self.selected)
            .is_some_and(|item| item.has_submenu())
    }
}

#[cfg(test)]
mod tests;
