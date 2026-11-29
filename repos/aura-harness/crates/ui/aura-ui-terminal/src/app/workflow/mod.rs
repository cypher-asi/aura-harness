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
mod secret;
pub use secret::webhook_selected;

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

/// What a link in the workflow's panel does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelLink {
    /// Open this agent's chat, from a run log
    Agent(String),
    /// Copy the webhook's secret
    CopySecret,
    /// Replace the webhook's secret with a new one
    RegenerateSecret,
}

/// A webhook ignition's secret, as the core told it once: the URL to call
/// and the secret to call it with. Only its hash is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookSecret {
    pub url: String,
    pub secret: String,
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
    /// The panel's links as drawn last: each one's cells and what it does
    pub links: Vec<(Rect, PanelLink)>,
    /// The webhook's secret, from the core's one and only telling of it:
    /// shown until the workflow closes, never again
    pub secret: Option<WebhookSecret>,
    /// The workflow as the core last stored it, when it came from the core:
    /// edits are saved against its version
    pub base: Option<aura_core_workflows::Workflow>,
    /// Edits made since the last save the core took, replayed onto a
    /// newer version when it refuses a save as stale
    pub unsaved: Vec<Edit>,
    /// What the core last said that the user should see: why a save or
    /// a request was refused
    pub notice: Option<String>,
    /// The canvas's cells when the front end draws it itself, and the
    /// parts of them no overlay covers (see [`App::hosted_workflow`])
    pub(crate) hosted: Option<Rect>,
    pub(crate) clip: Vec<Rect>,
}

/// An open workflow's canvas for a front end that draws it itself: the
/// editor (graph, view, selection, gesture), where on the grid, and the
/// run whose status the nodes show.
#[derive(Debug, Clone, Copy)]
pub struct HostedWorkflow<'a> {
    pub editor: &'a Editor,
    /// The grid cells the canvas is in
    pub area: Rect,
    /// The parts of `area` to draw it in: those nothing was drawn over
    pub clip: &'a [Rect],
    pub run: Option<&'a Run>,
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
            secret: None,
            base: None,
            unsaved: Vec::new(),
            notice: None,
            hosted: None,
            clip: Vec::new(),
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

    /// The open workflow's canvas, when the front end draws it
    /// ([`App::set_host_canvas`]) and it is on screen.
    #[must_use]
    pub fn hosted_workflow(&self) -> Option<HostedWorkflow<'_>> {
        let workflow = self.workflow.as_ref()?;
        Some(HostedWorkflow {
            editor: &workflow.editor,
            area: workflow.hosted?,
            clip: &workflow.clip,
            run: workflow.shown_run(),
        })
    }

    /// Once the frame is drawn: where a hosted canvas is still blank, for
    /// the front end to draw it in.
    pub(crate) fn take_workflow_canvas_marks(&mut self, buffer: &mut ratatui::buffer::Buffer) {
        let Some(workflow) = self.workflow.as_mut() else {
            return;
        };
        workflow.clip = match workflow.hosted {
            Some(area) => crate::app::flow::take_marks(buffer, area),
            None => Vec::new(),
        };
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

    /// Highlight the run before (`up`) or after the highlighted one.
    pub(super) fn move_run(&mut self, up: bool) {
        let last = self.runs.len().saturating_sub(1);
        let at = self.selected_run;
        self.selected_run = if up {
            at.saturating_sub(1)
        } else {
            (at + 1).min(last)
        };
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
mod secret_tests;
#[cfg(test)]
mod sync_tests;
#[cfg(test)]
mod tests;
