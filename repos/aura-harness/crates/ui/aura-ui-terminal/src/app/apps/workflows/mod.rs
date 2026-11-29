//! The WORKFLOWS app: every workflow, two rows each, and create, rename,
//! duplicate, delete, enable or disable and run now.
//!
//! The list comes from the workflows store (`WorkflowUpdate::SetList`),
//! asked for each time the tab is shown; the session sends it again after
//! every change and every run that ends. Actions go to the store as
//! `UiEvent::WorkflowRequest`; names are asked for on the input line
//! ([`prompt`]), and a delete goes only once the user answers `y` there.
//!
//! Picking a workflow opens it in the main area
//! ([`App::workflow_draws_center`]), where its canvas is drawn
//! (`renderer::workflow_canvas`).

mod prompt;
#[cfg(test)]
pub(crate) mod tests;

use super::super::{contains, App, NotificationType};
use crate::app::wheel_views::WheelList;
use crate::events::{UiEvent, WorkflowRequest, WorkflowSummary, WorkflowView};
use aura_core_workflows::WorkflowId;
use crossterm::event::{KeyCode, KeyEvent};
use prompt::Asking;
use ratatui::layout::Rect;

/// Rows each workflow takes in the list: its name line and its detail.
pub(crate) const WORKFLOW_ROWS: usize = 2;

/// The WORKFLOWS app's state.
#[derive(Debug, Default)]
pub(crate) struct WorkflowsState {
    rows: Vec<WorkflowView>,
    /// The highlighted workflow; `rows.len()` is "+ New workflow"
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

    /// The highlighted row; [`Self::workflows`]' length is "+ New workflow".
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
        let wanted = self.workflows.created.take().or(selected_id);
        let at = wanted.and_then(|id| self.workflows.rows.iter().position(|r| r.id == id));
        self.workflows.selected = at
            .unwrap_or(self.workflows.selected)
            .min(self.workflows.rows.len());
        if let Some(open) = &self.workflows.open {
            if !self.workflows.rows.iter().any(|row| &row.id == open) {
                self.workflows.open = None;
            }
        }
    }

    /// Show what a workflow action said.
    pub(in crate::app) fn show_workflow_notice(&mut self, said: Result<String, String>) {
        let (text, kind) = match said {
            Ok(text) => (text, NotificationType::Success),
            Err(text) => (text, NotificationType::Error),
        };
        self.notifications.current = Some((text, kind));
    }

    /// Keep the first workflow shown placed for `visible` workflows, the
    /// wheel's place or the highlight's.
    pub(crate) fn sync_workflows_scroll(&mut self, visible: usize) {
        let state = &mut self.workflows;
        state.scroll = self.panels.wheel.place(
            WheelList::Workflows,
            (
                state.scroll,
                state.selected.min(state.rows.len().saturating_sub(1)),
            ),
            (visible, state.rows.len()),
        );
    }

    /// The first workflow shown.
    #[must_use]
    pub const fn workflows_scroll(&self) -> usize {
        self.workflows.scroll
    }

    /// Record where the rows and "+ New workflow" were drawn this frame.
    pub(crate) fn set_workflow_areas(&mut self, rows: Rect, new_row: Rect) {
        self.workflows.rows_area = Some(rows);
        self.workflows.new_row_area = Some(new_row);
    }

    /// The tab came to the front: ask for the list again.
    pub(super) fn show_workflows_app(&mut self) {
        self.send_workflow_request(WorkflowRequest::List);
    }

    /// The workflow row at a screen cell, its two rows either; the list's
    /// length for "+ New workflow".
    pub(in crate::app) fn workflow_row_at(&self, column: u16, row: u16) -> Option<usize> {
        let state = &self.workflows;
        if contains(state.new_row_area, column, row) {
            return Some(state.rows.len());
        }
        let rows = state
            .rows_area
            .filter(|&r| contains(Some(r), column, row))?;
        let index = state.scroll + usize::from(row - rows.y) / WORKFLOW_ROWS;
        (index < state.rows.len()).then_some(index)
    }

    /// A click highlights the row and acts on it, as Enter does.
    pub(in crate::app) fn click_workflow_row(&mut self, column: u16, row: u16) {
        if let Some(index) = self.workflow_row_at(column, row) {
            self.workflows.selected = index;
            self.activate_workflow_row();
        }
    }

    /// Move the highlight `delta` rows, "+ New workflow" being the last.
    pub(in crate::app) fn move_workflow_highlight(&mut self, delta: isize) {
        let last = self.workflows.rows.len();
        self.workflows.selected = self
            .workflows
            .selected
            .saturating_add_signed(delta)
            .min(last);
    }

    /// The panel's keys: Up / Down pick a row, Enter opens it; `n` makes a
    /// workflow, `r` renames, `c` duplicates, `x` or Delete deletes after
    /// asking, `e` turns it on or off and `g` runs it now. Returns whether
    /// it took `key`.
    pub(super) fn handle_workflows_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Up => self.move_workflow_highlight(-1),
            KeyCode::Down => self.move_workflow_highlight(1),
            KeyCode::Enter => self.activate_workflow_row(),
            KeyCode::Left | KeyCode::Right => self.shift_agents_tab(key.code),
            KeyCode::Char('n') => self.ask_workflow_name(None),
            KeyCode::Delete | KeyCode::Char('x') => self.ask_delete_workflow(),
            KeyCode::Char(c @ ('r' | 'c' | 'e' | 'g')) => self.act_on_workflow(c),
            _ => return false,
        }
        true
    }

    /// Enter on the highlighted row: open it, or make one on "+ New".
    fn activate_workflow_row(&mut self) {
        match self.workflows.rows.get(self.workflows.selected) {
            Some(row) => {
                let id = row.id.clone();
                self.open_workflow(&id);
            }
            None => self.ask_workflow_name(None),
        }
    }

    /// `r`, `c`, `e` or `g` on the highlighted workflow.
    fn act_on_workflow(&mut self, key: char) {
        let Some(row) = self.workflows.rows.get(self.workflows.selected).cloned() else {
            self.notify_workflow("Pick a workflow first, or press n to make one");
            return;
        };
        if key == 'r' {
            return self.ask_workflow_name(Some(&row));
        }
        let Some(id) = workflow_id(&row.id) else {
            return;
        };
        let request = match key {
            'c' => WorkflowRequest::Duplicate(id),
            'e' => WorkflowRequest::SetEnabled {
                id,
                enabled: !row.enabled,
            },
            _ => WorkflowRequest::RunNow { id, payload: None },
        };
        self.send_workflow_request(request);
    }

    fn notify_workflow(&mut self, text: &str) {
        self.notifications.current = Some((text.to_string(), NotificationType::Warning));
    }

    fn send_workflow_request(&mut self, request: WorkflowRequest) {
        self.try_send_event(UiEvent::WorkflowRequest(request));
    }
}

/// `id` as the store names workflows; `None` for one it never would.
fn workflow_id(id: &str) -> Option<WorkflowId> {
    WorkflowId::new(id).ok()
}
