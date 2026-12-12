//! The agents panel's tabs are apps of their own. CHANNELS, PROJECTS,
//! AGENTS, BENCH and ARCHIVE each put their own thing on screen, and
//! remember it while another app is in front, so coming back to one shows
//! what it was left on, with its panels:
//!
//! - PROJECTS shows the listed agent it was left on; failing that the
//!   agent on screen if listed, the one under its highlight, or the first.
//! - AGENTS shows the latest instance of the permanent agent picked in it
//!   (a click; Enter still starts a new one, but for `coordinator`, which
//!   only a channel starts), or the highlighted one when none was picked,
//!   or says it has none. A channel's members count as instances too,
//!   though the projects list leaves them out (see `roster`).
//! - BENCH shows the benchmark, the new-benchmark form or the agent of a
//!   benchmark it was left on, else the highlighted benchmark, else the
//!   newest (see `bench`).
//! - ARCHIVE shows the archived agent it was left on, else the one under
//!   its highlight.
//! - CHANNELS opens the channel it was left on, else the highlighted or
//!   first one (see `channels`).
//! - WORKFLOWS shows the workflow it was left on, its canvas as it was,
//!   else opens the highlighted one, else the last listed, once its list
//!   is in (see `workflows`). Only while it is in front does the canvas
//!   take keys, the pointer or the front end's drawing.
//!
//! An app with nothing to show says so in the chat, and the right column
//! hides ([`App::app_empty`]). The session putting on screen an agent the
//! app in front does not show (a notification jumping to it, say) is the
//! user going to that agent: PROJECTS comes to the front with it, or
//! ARCHIVE for an archived one; from BENCH and WORKFLOWS too.
//!
//! What CHANNELS and PROJECTS were on outlives the run: a front end saves
//! [`App::last_selection`] on closing and hands it to the next run's
//! [`App::restore_selection`] (see `remembered`).
//!
//! CHANNELS shows none of the agent's chat tabs, nor does BENCH but for
//! an agent of a benchmark: coming to one of them turns the chat panel to
//! CHAT, and going back to an app with the tabs, or to an agent in BENCH,
//! gives the agent that was on screen the tab it was on.
//!
//! Each app lives in its own module; what the agents panel does with a
//! click, a right click, a hover or the wheel is handed to the app in
//! front here. The panel takes no keys: they go to the chat input.

mod agents_tab;
mod archive;
mod bench;
mod channel_member_chat;
mod channels;
mod empty;
pub(crate) mod integrations;
pub(crate) mod programmed;
pub(crate) use programmed::RosterRow;
mod projects;
mod remembered;
mod roster;
pub(crate) mod vault;
pub(crate) mod workflows;

pub use agents_tab::AgentsTab;
pub use archive::ArchiveRow;
pub(crate) use bench::BENCH_ROWS;
pub use bench::{
    BenchAgent, BenchMode, BenchRow, BenchState, FormField, WorkChoice, AUTO_CLASSIFIER,
    BY_DIFFICULTY, DEFAULT_AGAINST, DIFFICULTIES,
};
pub(crate) use channels::folds::{DayList, InfoSection};
pub(crate) use channels::queue_rows::{queue_line_of, queue_row_lines};
pub(super) use channels::ChannelState;
pub(crate) use channels::{
    channel_member_label, channel_member_row_name, entry_actions, ChannelRow, ChannelWelcome,
    DeliveredTodo, EntryAction, EntryPanel, HistoryItem, HistoryKind, InfoRepoSpot, MemberCardSpot,
    OutputRows, QueueLink, RowsKey, RunnerPanel, CHANNEL_MEMBER_ROWS, CLEAR_HISTORY, ENTRY_TITLE,
    HISTORY_ROWS, LIVE_RUN_SCHEME, QUEUE_ROWS,
};
#[cfg(test)]
pub(crate) use channels::{LandedMerge, PLANNER_GONE};
#[cfg(test)]
pub(crate) use empty::PICK_INTEGRATION;

use super::{contains, tab_at, App, ChatTab, HoverTarget, LastSelection, Pane, ProjectPick};
use ratatui::layout::Rect;

/// What each agent app showed, to show again when it comes back.
#[derive(Debug, Default)]
pub(super) struct AppMemory {
    /// The agent PROJECTS was left on in each project, the latest first:
    /// it comes back on the first one still listed. Seeded from the last
    /// run (see `remembered`).
    project_picks: Vec<ProjectPick>,
    /// The last run's selection, until the session first puts an agent
    /// on screen and it can be brought back
    restore: Option<LastSelection>,
    /// The selection last handed out by `take_selection_change`, so only
    /// a change is handed out again
    taken: Option<LastSelection>,
    /// Where each change of the selection goes to be saved, for a front
    /// end that saves it as it changes (see `remembered`)
    saver: Option<std::sync::mpsc::Sender<LastSelection>>,
    /// The archived agent ARCHIVE was left on
    archive: Option<String>,
    /// The permanent agent whose latest instance AGENTS shows
    roster: Option<String>,
    /// The channel CHANNELS has open, or had when it was left
    channel: Option<String>,
    /// The agent on screen when the user went from an app with the
    /// agent's chat tabs to one without, or in BENCH from an agent to a
    /// benchmark, and the tab it was on, which turned to CHAT: given back
    /// on going to an app or an agent with them
    chat_tab_before: Option<(String, ChatTab)>,
}

impl App {
    /// Which list the agents panel shows.
    #[must_use]
    pub const fn agents_tab(&self) -> AgentsTab {
        self.agents_tab
    }

    /// Record where the agents panel's header bar was drawn this frame,
    /// up to its first icon.
    pub fn set_agent_tabs_area(&mut self, area: Rect) {
        self.areas.agent_tabs = Some(area);
    }

    /// Record where each of [`AgentsTab::ICON_TABS`] was drawn this frame,
    /// in its order; `None` for an icon not drawn.
    pub(crate) fn set_agent_icon_areas(
        &mut self,
        areas: [Option<Rect>; AgentsTab::ICON_TABS.len()],
    ) {
        self.areas.agent_icons = areas;
    }

    /// Whether a screen cell is on the agents panel's header bar: its
    /// labelled tabs or an icon.
    pub(super) fn on_agent_tabs(&self, column: u16, row: u16) -> bool {
        contains(self.areas.agent_tabs, column, row) || self.agent_tab_at(column, row).is_some()
    }

    /// The icon tab at a screen cell.
    fn agent_icon_at(&self, column: u16, row: u16) -> Option<AgentsTab> {
        AgentsTab::ICON_TABS
            .into_iter()
            .zip(self.areas.agent_icons)
            .find(|&(_, area)| contains(area, column, row))
            .map(|(tab, _)| tab)
    }

    /// The tab whose label or icon is at a screen cell.
    pub(super) fn agent_tab_at(&self, column: u16, row: u16) -> Option<AgentsTab> {
        self.agent_icon_at(column, row)
            .or_else(|| tab_at(self.areas.agent_tabs, column, row, AgentsTab::layout))
    }

    /// Clicking a tab opens its list; clicking a row acts on the shown
    /// list. What a press on the agents panel does, once the hit is known.
    pub(super) fn act_agents(&mut self, column: u16, row: u16) {
        if self.on_agent_tabs(column, row) {
            if let Some(tab) = self.agent_tab_at(column, row) {
                self.show_agents_tab(tab);
            }
            return;
        }
        if self.on_list_search(column, row) {
            self.focus_list_search();
            return;
        }
        match self.agents_tab {
            AgentsTab::Channels => self.click_channel_row(column, row),
            AgentsTab::Projects => self.click_agent_row(column, row),
            AgentsTab::Roster => self.click_definition_row(column, row),
            AgentsTab::Bench => self.click_bench_row(column, row),
            AgentsTab::Archive => self.click_archived_row(column, row),
            AgentsTab::Integrations => {
                self.open_integration_menu_at(column, row, false);
            }
            AgentsTab::Workflows => self.click_workflow_row(column, row),
        }
    }

    /// What the pointer is over in the app in front's list, its search
    /// row included.
    pub(super) fn hovered_agents_panel(&self, column: u16, row: u16) -> Option<HoverTarget> {
        self.hovered_agents_row(column, row)
            .or_else(|| self.hovered_list_search(column, row))
    }

    /// What the pointer is over among the app in front's rows, the "+" of
    /// its search row (its "new" row) included.
    pub(in crate::app) fn hovered_agents_row(&self, column: u16, row: u16) -> Option<HoverTarget> {
        match self.agents_tab {
            AgentsTab::Projects => self.hovered_project_row(column, row),
            AgentsTab::Channels => self
                .channel_active_at(column, row)
                .map(HoverTarget::ChannelActive)
                .or_else(|| {
                    self.channel_row_at(column, row)
                        .map(HoverTarget::ChannelRow)
                }),
            AgentsTab::Roster => self.roster_row_at(column, row).map(|row| match row {
                RosterRow::Definition(index) => HoverTarget::DefinitionRow(index),
                RosterRow::Instance(index) => HoverTarget::InstanceRow(index),
            }),
            AgentsTab::Bench => self.bench_row_at(column, row).map(HoverTarget::BenchRow),
            AgentsTab::Archive => self.hovered_archive_row(column, row),
            AgentsTab::Integrations => self
                .integration_row_at(column, row)
                .map(HoverTarget::IntegrationRow),
            AgentsTab::Workflows => self
                .workflow_row_at(column, row)
                .map(HoverTarget::WorkflowRow),
        }
    }

    /// A right click on the agents panel: the menu of the row under the
    /// pointer in the app in front, if it has one. Returns whether a menu
    /// opened.
    pub(super) fn open_context_menu(&mut self, column: u16, row: u16) -> bool {
        self.context_menu = None;
        if self.on_list_search(column, row) {
            return false;
        }
        match self.agents_tab {
            AgentsTab::Projects => self.open_project_menu(column, row),
            AgentsTab::Archive => self.open_archive_menu(column, row),
            AgentsTab::Channels => self.open_channel_menu(column, row),
            AgentsTab::Integrations => self.open_integration_menu_at(column, row, true),
            AgentsTab::Roster | AgentsTab::Bench | AgentsTab::Workflows => {
                self.open_row_menu(Pane::Agents, column, row)
            }
        }
    }

    /// Show `tab`, as the user picking it: the app it replaces is
    /// remembered, and `tab` puts back what it showed.
    pub(super) fn show_agents_tab(&mut self, tab: AgentsTab) {
        if !self.switch_app(tab) {
            return;
        }
        match tab {
            AgentsTab::Channels => {
                if let Some(id) = self.channel_to_show() {
                    self.open_channel_by_id(&id);
                }
            }
            AgentsTab::Projects => {
                if let Some(id) = self.projects_app_agent() {
                    self.switch_on_screen(&id);
                }
            }
            AgentsTab::Roster => {
                if let Some(name) = self.roster_app_definition() {
                    self.open_definition(&name);
                }
            }
            AgentsTab::Bench => self.show_bench_app(),
            AgentsTab::Integrations => self.show_integrations_app(),
            AgentsTab::Workflows => self.show_workflows_app(),
            AgentsTab::Archive => {
                if let Some(id) = self.archive_app_agent() {
                    self.switch_on_screen(&id);
                }
            }
        }
    }

    /// Bring `tab` to the front, remembering what the app it replaces
    /// showed, without putting anything on screen: for callers whose next
    /// agent is on its way from the session. Returns whether the app
    /// changed.
    pub(super) fn switch_app(&mut self, tab: AgentsTab) -> bool {
        let was = self.agents_tab;
        self.set_agents_tab(tab);
        if was == tab {
            return false;
        }
        self.leave_list_search();
        self.remember_app(was);
        match was {
            AgentsTab::Channels => self.leave_channel_app(),
            AgentsTab::Bench => self.leave_bench_app(),
            _ => {}
        }
        match (self.has_agent_tabs(was), self.has_agent_tabs(tab)) {
            (true, false) => self.put_chat_tabs_away(),
            (false, true) => self.give_chat_tabs_back(),
            _ => {}
        }
        if tab == AgentsTab::Bench {
            self.enter_bench_app();
        }
        true
    }

    /// Whether `tab` shows an agent with all its chat tabs. CHANNELS shows
    /// CHAT and TERMINAL once a channel is open, and BENCH shows
    /// benchmarks, but for an agent of one.
    pub(in crate::app) fn has_agent_tabs(&self, tab: AgentsTab) -> bool {
        match tab {
            AgentsTab::Channels | AgentsTab::Integrations | AgentsTab::Workflows => false,
            AgentsTab::Bench => self.bench.shown_agent().is_some(),
            AgentsTab::Projects | AgentsTab::Roster | AgentsTab::Archive => true,
        }
    }

    /// Put the agent's chat tabs away for an app, or a view of BENCH,
    /// with none: the chat panel turns to CHAT, and the agent on screen
    /// and the tab it was on are kept to give back.
    pub(super) fn put_chat_tabs_away(&mut self) {
        self.apps.chat_tab_before = (!self.active_agent_id.is_empty())
            .then(|| (self.active_agent_id.clone(), self.chat_tab()));
        self.close_detail();
        if self.chat_tab() != ChatTab::Chat {
            self.show_chat_tab(ChatTab::Chat);
        }
    }

    /// Give the tab [`Self::put_chat_tabs_away`] kept back to its agent.
    pub(super) fn give_chat_tabs_back(&mut self) {
        if let Some((agent, chat_tab)) = self.apps.chat_tab_before.take() {
            self.give_chat_tab_back(&agent, chat_tab);
        }
    }

    /// Make `tab` the one shown, without entering or leaving any app: for
    /// callers that do that part themselves.
    pub(super) fn set_agents_tab(&mut self, tab: AgentsTab) {
        self.agents_tab = tab;
        self.pending.delete = None;
        self.pending.remove_project = None;
        self.pending.archive_channel = None;
        self.pending.agent_action = None;
        self.pending.clear_queue_history = None;
        self.pending.runner_move = None;
    }

    /// Note what `app`, being left, has on screen, to show it again.
    fn remember_app(&mut self, app: AgentsTab) {
        let on_screen = self.active_agent_id.clone();
        match app {
            AgentsTab::Projects if self.is_listed(&on_screen) => {
                self.note_project_pick(&on_screen);
            }
            AgentsTab::Archive if self.is_archived_agent(&on_screen) => {
                self.apps.archive = Some(on_screen);
            }
            AgentsTab::Channels => {
                if let Some(open) = self.open_channel().map(|channel| channel.id.clone()) {
                    self.apps.channel = Some(open);
                }
            }
            _ => {}
        }
    }

    fn is_listed(&self, agent_id: &str) -> bool {
        self.agents.iter().any(|agent| agent.id == agent_id)
    }

    fn is_archived_agent(&self, agent_id: &str) -> bool {
        self.archived.items.iter().any(|agent| agent.id == agent_id)
    }

    /// The agent PROJECTS shows on coming back.
    fn projects_app_agent(&self) -> Option<String> {
        let listed = |id: &&str| self.is_listed(id);
        self.remembered_agent()
            .or_else(|| Some(self.active_agent_id.as_str()).filter(listed))
            .map(str::to_string)
            .or_else(|| self.highlighted_agent())
            .or_else(|| self.agents.first().map(|agent| agent.id.clone()))
    }

    /// The agent ARCHIVE shows on coming back.
    fn archive_app_agent(&self) -> Option<String> {
        let archived = |id: &&str| self.is_archived_agent(id);
        self.apps
            .archive
            .as_deref()
            .filter(archived)
            .or_else(|| Some(self.active_agent_id.as_str()).filter(archived))
            .map(str::to_string)
            .or_else(|| self.archived.selected_item().map(|agent| agent.id.clone()))
    }

    /// The permanent agent AGENTS shows on coming back: the one picked
    /// last, while it exists, else the highlighted one.
    fn roster_app_definition(&self) -> Option<String> {
        self.apps
            .roster
            .clone()
            .filter(|name| self.definitions.items.iter().any(|d| d.name == *name))
            .or_else(|| self.selected_definition_name())
    }

    /// The session put the agent on screen; `switched` when it was not on
    /// screen before. See the module docs.
    pub(super) fn follow_active_agent(&mut self, switched: bool) {
        let shown = match self.agents_tab {
            AgentsTab::Channels => {
                self.follow_active_agent_out_of_channel();
                return;
            }
            AgentsTab::Projects => {
                let on_screen = self.active_agent_id.clone();
                self.note_project_pick(&on_screen);
                return;
            }
            // BENCH gave way to an agent it does not show before its tab
            // came back (`apply_active_agent`).
            AgentsTab::Bench | AgentsTab::Integrations | AgentsTab::Workflows => return,
            AgentsTab::Roster => self.roster_shows_instance(),
            AgentsTab::Archive => self.is_archived_agent(&self.active_agent_id),
        };
        if switched && !shown {
            self.follow_into_agent_app();
        }
    }

    /// Bring to the front the app that lists the agent on screen: ARCHIVE
    /// for an archived one, else PROJECTS. It stays on screen.
    pub(super) fn follow_into_agent_app(&mut self) {
        let tab = if self.is_archived_agent(&self.active_agent_id) {
            AgentsTab::Archive
        } else {
            AgentsTab::Projects
        };
        self.switch_app(tab);
    }
}
