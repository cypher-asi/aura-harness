//! The WORKFLOWS app: every workflow, two rows each (its name and node
//! count, then its last run), and create, rename, duplicate, delete,
//! enable or disable and run now, from the search row's `+` and each
//! row's menu. It has no keys of its own.
//!
//! The list comes from the workflows store (`WorkflowUpdate::SetList`),
//! asked for each time the tab is shown; the session sends it again after
//! every change and every run that ends. Actions go to the store as
//! `UiEvent::WorkflowRequest`; names are asked for on the input line
//! ([`prompt`]), and a delete goes only once the user answers `y` there.
//!
//! A workflow is always open in the main area while there is one
//! ([`App::workflow_draws_center`]), where its canvas is drawn
//! (`renderer::workflow_canvas`): a click opens one, and coming to the
//! app or its list arriving opens the highlighted one, else the last
//! listed. A workflow just made opens once listed; one gone from the list
//! closes, canvas and all. Leaving for another app keeps it open for
//! coming back.

mod prompt;
#[cfg(test)]
pub(crate) mod tests;

use super::super::{contains, App, NotificationType};
use crate::app::context_menu::{MenuItem, MenuTarget, RowMenu};
use crate::app::form_modal::{FormKind, NameForm, NameTarget};
use crate::app::list_search::{shown_indices, shown_position, SearchList};
use crate::app::wheel_views::WheelList;
use crate::events::{UiEvent, WorkflowRequest, WorkflowSummary, WorkflowView};
use aura_core_workflows::WorkflowId;
use prompt::Asking;
use ratatui::layout::Rect;

/// Rows each workflow takes in the list: its name line and its detail.
pub(crate) const WORKFLOW_ROWS: usize = 2;

/// The WORKFLOWS app's state.
#[derive(Debug, Default)]
pub(crate) struct WorkflowsState {
    pub(in crate::app) rows: Vec<WorkflowView>,
    /// The highlighted workflow; `rows.len()` is the search row's "+"
    selected: usize,
    loaded: bool,
    asking: Option<Asking>,
    /// The workflow open in the main area
    pub(in crate::app) open: Option<String>,
    rows_area: Option<Rect>,
    new_row_area: Option<Rect>,
    /// The first workflow shown; the wheel moves it ([`WheelList::Workflows`])
    pub(in crate::app) scroll: usize,
    /// A workflow just made, highlighted once the list shows it
    created: Option<String>,
}

impl App {
    /// The workflows listed, in order.
    #[must_use]
    pub fn workflows(&self) -> &[WorkflowView] {
        &self.workflows.rows
    }

    /// Whether the list has come from the session.
    #[must_use]
    pub const fn workflows_loaded(&self) -> bool {
        self.workflows.loaded
    }

    /// The highlighted row; [`Self::workflows`]' length is the search row's "+".
    #[must_use]
    pub const fn selected_workflow(&self) -> usize {
        self.workflows.selected
    }

    /// The workflow open in the main area, if any.
    #[must_use]
    pub fn open_workflow_id(&self) -> Option<&str> {
        self.workflows.open.as_deref()
    }

    /// The workflow called `id`.
    #[must_use]
    pub fn workflow(&self, id: &str) -> Option<&WorkflowView> {
        self.workflows.rows.iter().find(|row| row.id == id)
    }

    /// Whether WORKFLOWS is in front with a workflow open: its canvas
    /// takes the main area, as a benchmark does.
    #[must_use]
    pub(crate) fn workflow_draws_center(&self) -> bool {
        self.agents_tab == super::AgentsTab::Workflows
            && self
                .open_workflow_id()
                .and_then(|id| self.workflow(id))
                .is_some()
    }

    /// The chat panel's title while a workflow is open: its name, and
    /// what starts it and how many steps it has.
    pub(crate) fn workflow_chat_title(&self) -> Option<(String, String)> {
        let row = self.open_workflow_id().and_then(|id| self.workflow(id))?;
        let about = format!("{} · {} nodes", row.ignition.name(), row.nodes);
        Some((row.name.clone(), about))
    }

    /// Open workflow `id` in the main area.
    pub(crate) fn open_workflow(&mut self, id: &str) {
        if let Some(index) = self.workflows.rows.iter().position(|row| row.id == id) {
            self.workflows.selected = index;
            self.workflows.open = Some(id.to_string());
            // Its graph and runs, for the canvas (`app::workflow`).
            self.request_workflow(id);
        }
    }

    /// Show `rows` as the list, as the store's list would: for tests
    /// outside this module that draw a list without a store behind it.
    #[doc(hidden)]
    pub fn show_workflow_rows(&mut self, rows: Vec<WorkflowView>) {
        self.set_workflows(rows);
    }

    /// The store's list arrived: show it.
    pub(in crate::app) fn set_workflow_summaries(&mut self, list: &[WorkflowSummary]) {
        self.set_workflows(list.iter().map(WorkflowView::of).collect());
    }

    /// A run of workflow `id` started (`running`) or ended: its row says so
    /// before the list that follows a run's end comes.
    pub(in crate::app) fn mark_workflow_running(&mut self, id: &str, running: bool) {
        if let Some(row) = self.workflows.rows.iter_mut().find(|row| row.id == id) {
            row.running = running;
        }
    }

    /// A workflow was made: the next list shows it, highlighted.
    pub(in crate::app) fn workflow_created(&mut self, id: &str) {
        self.workflows.created = Some(id.to_string());
        self.show_workflow_notice(Ok("Workflow created".to_string()));
    }

    pub(in crate::app) fn set_workflows(&mut self, rows: Vec<WorkflowView>) {
        let selected_id = self
            .workflows
            .rows
            .get(self.workflows.selected)
            .map(|row| row.id.clone());
        self.workflows.rows = rows;
        self.workflows.loaded = true;
        // Keep the highlight on its workflow, wherever the list put it.
        let created = self.workflows.created.take();
        let wanted = created.clone().or(selected_id);
        let at = wanted.and_then(|id| self.workflows.rows.iter().position(|r| r.id == id));
        self.workflows.selected = at
            .unwrap_or(self.workflows.selected)
            .min(self.workflows.rows.len());
        self.close_unlisted_workflow();
        match created.filter(|id| self.workflow(id).is_some()) {
            // A workflow just made opens, as a click on it would.
            Some(id) => self.open_workflow(&id),
            None => self.open_shown_workflow(),
        }
    }

    /// Close the open workflow, its canvas too, once the list no longer
    /// has it: deleted, here or elsewhere.
    fn close_unlisted_workflow(&mut self) {
        let listed = |id: &str| self.workflow(id).is_some();
        let open_gone = self.workflows.open.as_deref().is_some_and(|id| !listed(id));
        let canvas_gone = self.open_workflow_graph_id().is_some_and(|id| !listed(id));
        if open_gone || canvas_gone {
            self.close_workflow_graph();
        }
    }

    /// With WORKFLOWS in front and its list in but nothing open, open the
    /// highlighted workflow, else the last one listed (the highlight is
    /// on the search row's "+", or past the end after a delete), as
    /// CHANNELS opens its channel on coming to it.
    fn open_shown_workflow(&mut self) {
        let state = &self.workflows;
        if self.agents_tab != super::AgentsTab::Workflows || !state.loaded || state.open.is_some() {
            return;
        }
        let row = state.rows.get(state.selected).or_else(|| state.rows.last());
        if let Some(id) = row.map(|row| row.id.clone()) {
            self.open_workflow(&id);
        }
    }

    /// Show what a workflow action said.
    pub(in crate::app) fn show_workflow_notice(&mut self, said: Result<String, String>) {
        let (text, kind) = match said {
            Ok(text) => (text, NotificationType::Success),
            Err(text) => (text, NotificationType::Error),
        };
        self.notifications.show(Some((text, kind)));
    }

    /// The workflows the list shows, by index: those whose name holds its
    /// search, all of them without one.
    #[must_use]
    pub(crate) fn shown_workflows(&self) -> Vec<usize> {
        let needle = self.search_needle(SearchList::Workflows);
        shown_indices(&self.workflows.rows, needle.as_deref(), |row| &row.name)
    }

    /// Keep the first workflow shown placed for `visible` workflows, the
    /// wheel's place or the highlight's, among those the search shows.
    pub(crate) fn sync_workflows_scroll(&mut self, visible: usize) {
        let shown = self.shown_workflows();
        let state = &mut self.workflows;
        let selected = state.selected.min(state.rows.len().saturating_sub(1));
        let at = shown_position(&shown, selected, state.rows.len());
        state.scroll = self.panels.wheel.place(
            WheelList::Workflows,
            (state.scroll, at.min(shown.len().saturating_sub(1))),
            (visible, shown.len()),
        );
    }

    /// The first workflow shown.
    #[must_use]
    pub const fn workflows_scroll(&self) -> usize {
        self.workflows.scroll
    }

    /// Record where the rows and the search row's "+", which makes a new
    /// workflow, were drawn this frame.
    pub(crate) fn set_workflow_areas(&mut self, rows: Rect, new_row: Rect) {
        self.workflows.rows_area = Some(rows);
        self.workflows.new_row_area = Some(new_row);
    }

    /// The tab came to the front: ask for the list again, and show the
    /// workflow it was left on, else open the highlighted one.
    pub(super) fn show_workflows_app(&mut self) {
        self.send_workflow_request(WorkflowRequest::List);
        self.open_shown_workflow();
    }

    /// The workflow at a screen cell, its two rows either, by its index;
    /// the list's length for the search row's "+".
    pub(in crate::app) fn workflow_row_at(&self, column: u16, row: u16) -> Option<usize> {
        let state = &self.workflows;
        if contains(state.new_row_area, column, row) {
            return Some(state.rows.len());
        }
        let rows = state
            .rows_area
            .filter(|&r| contains(Some(r), column, row))?;
        let at = state.scroll + usize::from(row - rows.y) / WORKFLOW_ROWS;
        self.shown_workflows().get(at).copied()
    }

    /// A click highlights the row and opens its workflow, or asks for a
    /// new one's name (NEW WORKFLOW) on the search row's "+".
    pub(in crate::app) fn click_workflow_row(&mut self, column: u16, row: u16) {
        let Some(index) = self.workflow_row_at(column, row) else {
            return;
        };
        self.workflows.selected = index;
        match self.workflows.rows.get(index) {
            Some(row) => {
                let id = row.id.clone();
                self.open_workflow(&id);
            }
            None => {
                let form = NameForm::new(NameTarget::Workflow);
                self.open_form_dialog(FormKind::Name(form));
            }
        }
    }

    /// The menu of the workflow at a screen cell, highlighting it: open,
    /// rename, duplicate, turn on or off, run now and delete.
    pub(in crate::app) fn workflow_menu_at(&mut self, column: u16, row: u16) -> Option<RowMenu> {
        let index = self.workflow_row_at(column, row)?;
        let id = self.workflows.rows.get(index)?.id.clone();
        self.workflows.selected = index;
        let items = vec![
            MenuItem::Open,
            MenuItem::Rename,
            MenuItem::Duplicate,
            MenuItem::Enable,
            MenuItem::RunNow,
            MenuItem::Delete,
        ];
        Some((MenuTarget::Workflow(id), items))
    }

    /// Run `item` of workflow `id`'s menu.
    pub(in crate::app) fn run_workflow_item(&mut self, item: MenuItem, id: &str) {
        let Some(row) = self.workflow(id).cloned() else {
            return;
        };
        let request = |id| match item {
            MenuItem::Duplicate => Some(WorkflowRequest::Duplicate(id)),
            MenuItem::Enable => Some(WorkflowRequest::SetEnabled {
                id,
                enabled: !row.enabled,
            }),
            MenuItem::RunNow => Some(WorkflowRequest::RunNow { id, payload: None }),
            _ => None,
        };
        match item {
            MenuItem::Open => self.open_workflow(id),
            MenuItem::Rename => self.ask_workflow_name(&row),
            MenuItem::Delete => self.ask_delete_workflow(&row),
            _ => {
                if let Some(request) = workflow_id(id).and_then(request) {
                    self.send_workflow_request(request);
                }
            }
        }
    }

    fn notify_workflow(&mut self, text: &str) {
        self.notifications
            .show(Some((text.to_string(), NotificationType::Warning)));
    }

    fn send_workflow_request(&mut self, request: WorkflowRequest) {
        self.try_send_event(UiEvent::WorkflowRequest(request));
    }
}

/// `id` as the store names workflows; `None` for one it never would.
fn workflow_id(id: &str) -> Option<WorkflowId> {
    WorkflowId::new(id).ok()
}
