//! The AGENTS app: the roster of permanent agents, and selecting,
//! spawning, editing, and deleting them.
//!
//! An instance of a permanent agent is any agent made from it: a listed
//! one, an archived one, or a member of a channel, which the projects
//! list leaves out unless its channel works in a project. Each
//! channel's coordinator is an instance of `coordinator`, which only
//! making a channel starts, so its menu has no Start.

use crate::app::context_menu::{MenuItem, MenuTarget, RowMenu};
use crate::app::form_modal::{FormKind, NameForm, NameTarget};
use crate::app::list_search::{shown_indices, shown_position, SearchList};
use crate::app::wheel_views::WheelList;
use crate::app::{contains, AgentsTab, App, NotificationType, RosterRow};
use crate::events::{AgentDefinitionSummary, AgentSummary, UiEvent};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use std::path::PathBuf;

/// The permanent agent every channel's coordinator is an instance of.
const COORDINATOR_DEFINITION: &str = "coordinator";

/// What AGENTS says about `coordinator` with no instance: only making a
/// channel starts one.
const NO_COORDINATOR: &str = "No coordinator has run yet. Make a channel to start one.";

/// What the chat says in AGENTS when the permanent agent `name` has no
/// instance.
pub(super) fn no_instance_message(name: &str) -> String {
    if let Some(agent) = crate::events::ProgrammedAgent::named(name) {
        agent.no_instance().to_string()
    } else if name == COORDINATOR_DEFINITION {
        NO_COORDINATOR.to_string()
    } else {
        format!("No {name} agent has run yet. Start in its menu (a right click) starts one.")
    }
}

impl App {
    /// Permanent agents shown in the panel.
    #[must_use]
    pub fn definitions(&self) -> &[AgentDefinitionSummary] {
        &self.definitions.items
    }

    /// Highlighted row in the roster (the last row is
    /// the search row's "+").
    #[must_use]
    pub const fn selected_definition(&self) -> usize {
        self.definitions.selected
    }

    /// First visible row of the roster.
    #[must_use]
    pub const fn definitions_scroll(&self) -> usize {
        self.definitions.scroll
    }

    /// The permanent agents the roster lists, by index: those whose name
    /// holds its search, all of them without one.
    #[must_use]
    pub(crate) fn shown_definitions(&self) -> Vec<usize> {
        let needle = self.search_needle(SearchList::Roster);
        shown_indices(self.definitions(), needle.as_deref(), |d| &d.name)
    }

    /// Keep the highlighted row inside a list `visible_rows` tall, among
    /// the agents shown. The search row's "+" is over the list, so it
    /// never scrolls.
    pub fn sync_definitions_scroll(&mut self, visible_rows: usize) {
        let len = self.definitions.len();
        let shown: Vec<usize> = self
            .shown_roster_rows()
            .into_iter()
            .map(|row| match row {
                RosterRow::Definition(index) => index,
                RosterRow::Instance(index) => len + 1 + index,
            })
            .collect();
        let list = &self.definitions;
        let at = shown_position(&shown, list.selected, list.len());
        self.definitions.scroll = self.panels.wheel.place(
            WheelList::Roster,
            (list.scroll, at),
            (visible_rows, shown.len()),
        );
    }

    /// Record where the permanent agents rows were drawn this frame.
    pub fn set_definition_rows_area(&mut self, area: Rect) {
        self.areas.definition_rows = Some(area);
    }

    /// Record where the search row's "+", which makes a new permanent
    /// agent, was drawn this frame.
    pub fn set_new_agent_area(&mut self, area: Rect) {
        self.areas.new_agent_row = Some(area);
    }

    /// Roster row drawn at a screen cell: a permanent agent, by its index
    /// among them, the search row's "+" (index `definitions.len()`), or a
    /// programmed agent's instance.
    pub(in crate::app) fn roster_row_at(&self, column: u16, row: u16) -> Option<RosterRow> {
        if contains(self.areas.new_agent_row, column, row) {
            return Some(RosterRow::Definition(self.definitions.len()));
        }
        let rows = self
            .areas
            .definition_rows
            .filter(|&rows| contains(Some(rows), column, row))?;
        let at = self.definitions.scroll + usize::from(row - rows.y);
        self.shown_roster_rows().get(at).copied()
    }

    /// File the user asked to edit, once. The terminal opens it in the
    /// editor and then calls [`Self::editor_closed`].
    pub fn take_editor_request(&mut self) -> Option<PathBuf> {
        self.pending.editor_request.take()
    }

    /// Report that the editor opened for `path` exited.
    pub fn editor_closed(&mut self, path: PathBuf, result: &std::io::Result<()>) {
        self.ticks.redraw = true;
        if self.input_editor_closed(&path, result) {
            return;
        }
        if let Err(e) = result {
            self.notifications.show(Some((
                format!("Could not open editor: {e}"),
                NotificationType::Error,
            )));
        }
        self.send(UiEvent::DefinitionEdited(path));
    }

    pub(in crate::app) fn set_definitions(&mut self, definitions: Vec<AgentDefinitionSummary>) {
        self.definitions.items = definitions;
        self.definitions.selected = self.definitions.selected.min(self.definitions.len());
    }

    pub(in crate::app) fn select_definition_row(&mut self, row: usize) {
        self.definitions.selected = row.min(self.definitions.len());
    }

    pub(in crate::app) fn selected_definition_name(&self) -> Option<String> {
        self.definitions.selected_item().map(|d| d.name.clone())
    }

    /// The menu of the permanent agent at a screen cell, highlighting it:
    /// start an instance, edit it and delete it. `coordinator` has no
    /// Start: the session starts one only for a new channel. A programmed
    /// agent has no menu: its behavior is code, and the app starts it. An
    /// instance's row has its own ([`Self::instance_menu`]).
    pub(in crate::app) fn definition_menu_at(&mut self, column: u16, row: u16) -> Option<RowMenu> {
        let index = match self.roster_row_at(column, row)? {
            RosterRow::Definition(index) => index,
            RosterRow::Instance(index) => return self.instance_menu(index),
        };
        let definition = self.definitions().get(index)?;
        let name = definition.name.clone();
        let programmed = definition.programmed.is_some();
        self.select_definition_row(index);
        if programmed {
            return None;
        }
        let start = (name != COORDINATOR_DEFINITION).then_some(MenuItem::Start);
        let items = start.into_iter().chain([MenuItem::Edit, MenuItem::Delete]);
        Some((MenuTarget::Definition(name), items.collect()))
    }

    /// Run `item` of permanent agent `name`'s menu.
    pub(in crate::app) fn run_definition_item(&mut self, item: MenuItem, name: &str) {
        let Some(index) = self.definitions().iter().position(|d| d.name == name) else {
            return;
        };
        self.select_definition_row(index);
        match item {
            MenuItem::Start => self.instantiate_definition(name),
            MenuItem::Edit => self.edit_definition(Some(name.to_string())),
            MenuItem::Delete => self.request_delete_selected(),
            _ => {}
        }
    }

    /// Every agent that can be an instance of a permanent agent, each
    /// once, with whether it is listed: the listed ones, the archived
    /// ones, then the channel members neither of those holds.
    fn known_agents(&self) -> impl Iterator<Item = (&AgentSummary, bool)> + '_ {
        let listed = self.agents.iter().map(|agent| (agent, true));
        let archived = self.archived.items.iter().map(|agent| (agent, false));
        let members = self
            .channels()
            .iter()
            .flat_map(|channel| channel.members.iter())
            .filter(|member| !self.is_listed(&member.id) && !self.is_archived_agent(&member.id))
            .map(|member| (member, false));
        listed.chain(archived).chain(members)
    }

    /// Latest instance of the permanent agent `name`, listed, archived or
    /// in a channel: the one that last did something, a listed one on a
    /// tie.
    #[must_use]
    pub(crate) fn latest_instance(&self, name: &str) -> Option<&str> {
        self.known_agents()
            .filter(|(agent, _)| agent.definition.as_deref() == Some(name))
            .max_by_key(|(agent, listed)| (agent.last_active_ms, *listed))
            .map(|(agent, _)| agent.id.as_str())
    }

    /// Show the latest instance of the permanent agent `name` in AGENTS,
    /// or that it has none. A channel's member comes on screen as CHANNELS
    /// puts its coordinator there, though the projects list leaves it out.
    pub(in crate::app) fn open_definition(&mut self, name: &str) {
        self.apps.roster = Some(name.to_string());
        if let Some(agent) = self.programmed_definition(name) {
            self.open_programmed(agent);
            return;
        }
        if let Some(id) = self.latest_instance(name).map(str::to_string) {
            self.switch_on_screen(&id);
        }
    }

    /// Whether the agent on screen is an instance of the permanent agent
    /// AGENTS shows.
    pub(super) fn roster_shows_instance(&self) -> bool {
        let Some(name) = self.apps.roster.as_deref() else {
            return false;
        };
        self.known_agents().any(|(agent, _)| {
            agent.id == self.active_agent_id && agent.definition.as_deref() == Some(name)
        })
    }

    /// Start an instance of the permanent agent `name` and switch to it.
    /// A programmed agent is only started by the app: the chat says so.
    pub(in crate::app) fn instantiate_definition(&mut self, name: &str) {
        if let Some(agent) = self.programmed_definition(name) {
            self.notifications.show(Some((
                format!(
                    "{name} is a programmed agent: the app starts it. {}",
                    agent.no_instance()
                ),
                NotificationType::Warning,
            )));
            return;
        }
        self.send(UiEvent::InstantiateDefinition(name.to_string()));
        // The new instance becomes the active agent, listed under Projects.
        self.switch_app(AgentsTab::Projects);
    }

    /// Add an instance of the permanent agent `name` to the active agent's
    /// project and switch to it. Agents run in parallel, so this works
    /// mid-turn too.
    pub(in crate::app) fn add_definition_to_project(&mut self, name: &str) {
        if self.programmed_definition(name).is_some() {
            return self.instantiate_definition(name);
        }
        self.send(UiEvent::AddDefinitionToProject(name.to_string()));
        self.switch_app(AgentsTab::Projects);
    }

    /// Open the permanent agent `name` in the editor, or a new one for `None`.
    pub(in crate::app) fn edit_definition(&mut self, name: Option<String>) {
        self.send(UiEvent::EditDefinition(name));
    }

    /// Open NEW AGENT, which names a new permanent agent and opens it in
    /// the editor.
    pub(in crate::app) fn start_new_definition(&mut self) {
        let form = NameForm::new(NameTarget::Agent);
        self.open_form_dialog(FormKind::Name(form));
    }

    /// Ask to confirm deleting the highlighted permanent agent.
    pub(in crate::app) fn request_delete_selected(&mut self) {
        let Some(name) = self.selected_definition_name() else {
            return;
        };
        self.notifications.show(Some((
            format!("Delete permanent agent {name}? Press y to confirm"),
            NotificationType::Warning,
        )));
        self.pending.delete = Some(name);
    }

    /// Resolve a pending deletion with `key`. Returns `false` when nothing
    /// was pending.
    pub(in crate::app) fn handle_pending_delete(&mut self, key: KeyEvent) -> bool {
        let Some(name) = self.pending.delete.take() else {
            return false;
        };
        if matches!(key.code, KeyCode::Char('y' | 'Y')) {
            self.send(UiEvent::DeleteDefinition(name));
        }
        true
    }

    /// Clicking a row highlights it and shows its latest instance's chat;
    /// clicking the search row's "+" asks for a new one's name (NEW
    /// AGENT).
    pub(in crate::app) fn click_definition_row(&mut self, column: u16, row: u16) {
        let index = match self.roster_row_at(column, row) {
            Some(RosterRow::Definition(index)) => index,
            Some(RosterRow::Instance(index)) => return self.open_instance(index),
            None => return,
        };
        self.definitions.selected = index;
        match self.selected_definition_name() {
            Some(name) => self.open_definition(&name),
            None => self.start_new_definition(),
        }
    }

    fn send(&self, event: UiEvent) {
        if let Some(tx) = &self.link.event_tx {
            let _ = tx.try_send(event);
        }
    }
}
