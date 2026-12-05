//! One workflow open in the app: its canvas in the chat column, and in the
//! right column its panel, a standard side panel with HISTORY (its runs,
//! and a run's detail) and NODE (the selected node's settings) tabs
//! ([`WorkflowTab`], see `panel`).
//!
//! The WORKFLOWS tab opens one with [`App::open_workflow`] and closes it
//! with [`App::close_workflow_graph`]. While it is on screen (WORKFLOWS in
//! front, [`App::workflow_on_screen`]) it takes the pointer over its canvas
//! and its panel, and the canvas's keys while nothing is typed in the
//! input line. Another app in front keeps it as it was, out of sight, for
//! when WORKFLOWS comes back. Each edit made on the canvas waits in
//! [`App::take_workflow_edits`] for the workflows core to validate and
//! save it.
//!
//! A right click on the canvas opens its menu (`menu.rs`), and the bar on
//! its top row runs the workflow and says how its runs stand
//! (`run_bar.rs`).

mod core_sync;
mod input;
mod menu;
mod panel;
pub(crate) mod run_bar;
mod secret;
mod settings;
mod tab;
mod tools;
pub(crate) use panel::RUN_ROWS;
pub use secret::webhook_selected;
pub use settings::NodeField;
pub use tab::WorkflowTab;
pub use tools::CanvasTools;

use super::{AgentsTab, App};
use crate::canvas::{Edit, Editor, Graph, Run, Selected, View};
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
    /// Back from a run's detail to the runs
    Back,
    /// Edit this setting of the selected node
    Setting(NodeField),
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
    /// HISTORY's runs, newest first, the canvas's run highlighted
    #[default]
    History,
    /// Run `run`'s detail in HISTORY: its outcome and times, then its
    /// steps in the order they ran
    Log { run: usize },
    /// NODE: the selected node's settings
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
    /// The panel's rows as drawn last, for the pointer
    pub panel_rows: Option<Rect>,
    /// The first run of HISTORY on screen, or the first line of a
    /// document (a run's detail, NODE)
    pub panel_scroll: usize,
    /// Where the terminal drew the panel's tab bar last
    pub tabs_area: Option<Rect>,
    /// The canvas's selection the panel last followed, so the panel
    /// changes tab only when the selection does
    pub followed: Option<Selected>,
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
    /// The canvas's menus' agents and its run bar
    pub(crate) tools: CanvasTools,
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
            tabs_area: None,
            followed: None,
            links: Vec::new(),
            secret: None,
            base: None,
            unsaved: Vec::new(),
            notice: None,
            hosted: None,
            clip: Vec::new(),
            tools: CanvasTools::default(),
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

    /// Whether the open workflow is on screen: WORKFLOWS is in front with
    /// one open. Another app in front keeps it, out of sight and taking no
    /// keys, pointer or canvas of the front end's, until WORKFLOWS comes
    /// back to it.
    #[must_use]
    pub(crate) fn workflow_on_screen(&self) -> bool {
        self.agents_tab == AgentsTab::Workflows && self.workflow.is_some()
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
    /// ([`App::set_host_canvas`]) and it is on screen: `None` while
    /// another app is in front.
    #[must_use]
    pub fn hosted_workflow(&self) -> Option<HostedWorkflow<'_>> {
        if !self.workflow_on_screen() {
            return None;
        }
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
        let on_screen = self.workflow_on_screen();
        let Some(workflow) = self.workflow.as_mut() else {
            return;
        };
        if !on_screen {
            // Not drawn this frame: the cells it had are another app's.
            workflow.hosted = None;
        }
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

    /// Show the selected node's settings (NODE), or HISTORY's runs when
    /// nothing is selected, once the canvas's selection changed: a tab
    /// picked by hand stays while the selection does.
    pub(super) fn follow_selection(&mut self) {
        let selected = self.editor.selected();
        if selected == self.followed {
            return;
        }
        self.followed = selected;
        let node = self.editor.selected_node().is_some();
        let panel = match (node, self.panel) {
            (true, _) => WorkflowPanel::Settings,
            (false, WorkflowPanel::Settings) => WorkflowPanel::History,
            (false, panel) => panel,
        };
        if panel != self.panel {
            self.panel = panel;
            self.panel_scroll = 0;
        }
    }
}

#[cfg(test)]
mod menu_tests;
#[cfg(test)]
mod run_bar_tests;
#[cfg(test)]
mod secret_tests;
#[cfg(test)]
mod settings_tests;
#[cfg(test)]
mod sync_tests;
#[cfg(test)]
mod tests;
