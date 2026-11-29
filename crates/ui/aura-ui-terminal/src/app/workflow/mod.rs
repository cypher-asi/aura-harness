//! One workflow open in the app: its canvas in the chat column, and in the
//! right column its run history, a run's log or the selected node's
//! settings.
//!
//! The WORKFLOWS tab opens one with [`App::open_workflow`] and closes it
//! with [`App::close_workflow`]. While one is open it takes the pointer
//! over its canvas and its panel, and the keys while the chat column has
//! the focus. Each edit made on the canvas waits in
//! [`App::take_workflow_edits`] for the workflows core to validate and
//! save it.

mod core_sync;
mod input;

use super::App;
use crate::canvas::{Edit, Editor, Graph, Run, View};
use crate::events::UiEvent;
use ratatui::layout::Rect;

/// A workflow as the app is given it to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowGraph {
    pub id: String,
    pub name: String,
    pub graph: Graph,
    /// Its runs, newest first
    pub runs: Vec<Run>,
}

/// What the right column shows of the open workflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkflowPanel {
    /// Every run, newest first, `selected` highlighted
    #[default]
    History,
    /// Run `run`'s steps, in the order they ran
    Log { run: usize },
    /// The selected node's settings
    Settings,
}

/// A workflow open on screen.
#[derive(Debug, Clone)]
pub struct OpenWorkflow {
    pub id: String,
    pub name: String,
    pub editor: Editor,
    pub runs: Vec<Run>,
    pub panel: WorkflowPanel,
    /// The highlighted run of the history
    pub selected_run: usize,
    /// The panel's rows as drawn last, and its first row, for the pointer
    pub panel_rows: Option<Rect>,
    pub panel_scroll: usize,
    /// The agent links of the log as drawn last: each one's cells and the
    /// agent it opens
    pub links: Vec<(Rect, String)>,
    /// The workflow as the core last stored it, when it came from the core:
    /// edits are saved against its version
    pub base: Option<aura_core_workflows::Workflow>,
    /// Edits made since the last save the core took, replayed onto a
    /// newer version when it refuses a save as stale
    pub unsaved: Vec<Edit>,
    /// What the core last said that the user should see: why a save or
    /// a request was refused
    pub notice: Option<String>,
}

impl App {
    /// Open `workflow`: its canvas in the chat column, its runs in the
    /// right column.
    pub fn open_workflow_graph(&mut self, workflow: WorkflowGraph) {
        let mut editor = Editor::new(workflow.graph);
        editor.view = View::default();
        self.workflow = Some(OpenWorkflow {
            id: workflow.id,
            name: workflow.name,
            editor,
            runs: workflow.runs,
            panel: WorkflowPanel::History,
            selected_run: 0,
            panel_rows: None,
            panel_scroll: 0,
            links: Vec::new(),
            base: None,
            unsaved: Vec::new(),
            notice: None,
        });
        self.ticks.redraw = true;
    }

    /// Close the open workflow; the chat and side panels come back, and
    /// the WORKFLOWS list no longer has it open.
    pub fn close_workflow_graph(&mut self) {
        self.workflow = None;
        self.workflows.open = None;
        self.ticks.redraw = true;
    }

    /// The open workflow's id.
    #[must_use]
    pub fn open_workflow_graph_id(&self) -> Option<&str> {
        self.workflow.as_ref().map(|w| w.id.as_str())
    }

    /// The open workflow.
    #[must_use]
    pub const fn open_workflow_state(&self) -> Option<&OpenWorkflow> {
        self.workflow.as_ref()
    }

    /// The open workflow, to draw it.
    pub(crate) const fn open_workflow_mut(&mut self) -> Option<&mut OpenWorkflow> {
        self.workflow.as_mut()
    }

    /// The edits made on the canvas since last asked, for the core.
    pub fn take_workflow_edits(&mut self) -> Vec<Edit> {
        self.workflow
            .as_mut()
            .map(|w| w.editor.take_edits())
            .unwrap_or_default()
    }

    /// Open agent `agent_id`'s chat, from a run log's link.
    pub(super) fn open_workflow_agent(&mut self, agent_id: String) {
        self.try_send_event(UiEvent::SelectAgent(agent_id));
    }
}

impl OpenWorkflow {
    /// The run the canvas shows the status of: the log's, else the
    /// history's highlighted one.
    #[must_use]
    pub fn shown_run(&self) -> Option<&Run> {
        match self.panel {
            WorkflowPanel::Log { run } => self.runs.get(run),
            WorkflowPanel::History | WorkflowPanel::Settings => self.runs.get(self.selected_run),
        }
    }

    /// Show the selected node's settings, or the history when nothing is
    /// selected, after the canvas's selection changed.
    pub(super) fn follow_selection(&mut self) {
        let node = self.editor.selected_node().is_some();
        self.panel = match (node, self.panel) {
            (true, _) => WorkflowPanel::Settings,
            (false, WorkflowPanel::Settings) => WorkflowPanel::History,
            (false, panel) => panel,
        };
    }
}

#[cfg(test)]
mod sync_tests;
#[cfg(test)]
mod tests;
