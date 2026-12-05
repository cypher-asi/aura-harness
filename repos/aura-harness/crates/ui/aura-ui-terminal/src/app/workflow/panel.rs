//! The open workflow's right-hand panel under the pointer and the wheel:
//! its tab bar, HISTORY's runs, and the links and buttons of a run's
//! detail and of NODE.
//!
//! A click on a tab shows it (HISTORY from a run's detail goes back to the
//! runs), on a run opens its detail, and on a link or button does what it
//! says ([`App::follow_panel_link`]). The pointer lights what it is on.
//! The wheel scrolls HISTORY a run a notch and a document by lines,
//! through the side panel's wheel (`Pane::Side`), as a front end that
//! scrolls panels in pixels does too.

use super::{App, OpenWorkflow, WorkflowPanel, WorkflowTab};
use crate::app::wheel_views::wheeled;
use crate::app::{contains, tab_at, HoverTarget, Pane, PaneTab};
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

/// Rows each run takes in HISTORY: what started it and how long it took,
/// then when it started and how it ended.
pub(crate) const RUN_ROWS: usize = 2;

/// Rows a notch of the wheel scrolls the panel's documents by, as the
/// terminal's wheel scrolls the other panels.
const NOTCH: isize = 3;

impl WorkflowPanel {
    /// The tab this view is in: a run's detail is HISTORY's.
    #[must_use]
    pub const fn tab(self) -> WorkflowTab {
        match self {
            Self::History | Self::Log { .. } => WorkflowTab::History,
            Self::Settings => WorkflowTab::Node,
        }
    }
}

impl App {
    /// The tab the open workflow's panel shows, while one is open.
    #[must_use]
    pub fn workflow_tab(&self) -> Option<WorkflowTab> {
        self.workflow.as_ref().map(|workflow| workflow.panel.tab())
    }

    /// Show `tab` of the open workflow's panel, as a click on it does:
    /// HISTORY shows the runs, from a run's detail too, and NODE the
    /// selected node.
    pub(crate) fn show_workflow_tab(&mut self, tab: WorkflowTab) {
        let Some(workflow) = self.workflow.as_mut() else {
            return;
        };
        let panel = match tab {
            WorkflowTab::History => WorkflowPanel::History,
            WorkflowTab::Node => WorkflowPanel::Settings,
        };
        if workflow.panel != panel {
            workflow.panel = panel;
            workflow.panel_scroll = 0;
        }
        self.ticks.redraw = true;
    }

    /// Back from a run's detail to HISTORY's runs.
    pub(super) fn show_workflow_runs(&mut self) {
        self.show_workflow_tab(WorkflowTab::History);
    }

    /// The pointer over the open workflow's panel. Returns whether it
    /// took the event, which it always does.
    pub(super) fn workflow_panel_mouse(&mut self, mouse: MouseEvent) -> bool {
        let (column, row) = (mouse.column, mouse.row);
        match mouse.kind {
            MouseEventKind::Moved => self.hover = self.workflow_panel_hover(column, row),
            MouseEventKind::ScrollUp => self.wheel_panel_rows(Pane::Side, -NOTCH),
            MouseEventKind::ScrollDown => self.wheel_panel_rows(Pane::Side, NOTCH),
            MouseEventKind::Down(MouseButton::Left) => {
                self.press_workflow_panel(column, row);
                self.hover = self.workflow_panel_hover(column, row);
            }
            _ => {}
        }
        true
    }

    /// A press on the panel: a tab, a link or button, or a run.
    fn press_workflow_panel(&mut self, column: u16, row: u16) {
        match self.workflow_panel_hover(column, row) {
            Some(HoverTarget::WorkflowTab(tab)) => self.select_pane_tab(PaneTab::Workflow(tab)),
            Some(HoverTarget::WorkflowLink(index)) => {
                let workflow = self.workflow.as_ref();
                let link = workflow.and_then(|w| w.links.get(index)).cloned();
                if let Some((_, link)) = link {
                    self.follow_panel_link(link);
                }
            }
            Some(HoverTarget::WorkflowRun(run)) => self.open_run_log(run),
            _ => {}
        }
    }

    /// What of the open workflow's panel is at a screen cell, from the
    /// last frame: a tab of its bar, a link or button, or one of
    /// HISTORY's runs.
    #[must_use]
    pub(crate) fn workflow_panel_hover(&self, column: u16, row: u16) -> Option<HoverTarget> {
        let workflow = self
            .workflow
            .as_ref()
            .filter(|_| self.workflow_on_screen())?;
        if let Some(tab) = tab_at(workflow.tabs_area, column, row, WorkflowTab::layout) {
            return Some(HoverTarget::WorkflowTab(tab));
        }
        let links = workflow.links.iter();
        if let Some(index) = links
            .map(|(at, _)| *at)
            .position(|at| contains(Some(at), column, row))
        {
            return Some(HoverTarget::WorkflowLink(index));
        }
        run_at(workflow, column, row).map(HoverTarget::WorkflowRun)
    }

    /// Put out what the pointer lit in the panel, once it left it.
    pub(super) fn clear_workflow_panel_hover(&mut self) {
        if matches!(
            self.hover,
            Some(
                HoverTarget::WorkflowTab(_)
                    | HoverTarget::WorkflowRun(_)
                    | HoverTarget::WorkflowLink(_)
            )
        ) {
            self.hover = None;
        }
    }

    /// Show run `run`'s detail in HISTORY, asking the core for its steps
    /// if they haven't come yet. The canvas shows its nodes' outcomes.
    pub(super) fn open_run_log(&mut self, run: usize) {
        let Some(workflow) = self.workflow.as_mut() else {
            return;
        };
        workflow.selected_run = run;
        workflow.panel = WorkflowPanel::Log { run };
        workflow.panel_scroll = 0;
        let wanted = workflow
            .runs
            .get(run)
            .filter(|r| r.needs_log() && workflow.base.is_some());
        if let Some(id) = wanted.map(|r| r.id.clone()) {
            self.request_run_log(&id);
        }
    }

    /// Scroll the panel `delta` of its units, leaving every highlight
    /// alone: runs in HISTORY's list, lines in a document. The next frame
    /// keeps it inside what there is.
    pub(crate) fn scroll_workflow_panel(&mut self, delta: isize) {
        if let Some(workflow) = self.workflow.as_mut() {
            workflow.panel_scroll = wheeled(workflow.panel_scroll, delta);
        }
    }

    /// Whether the panel lists HISTORY's runs, which the wheel scrolls a
    /// run a notch.
    #[must_use]
    pub(crate) fn workflow_lists_runs(&self) -> bool {
        self.workflow
            .as_ref()
            .is_some_and(|workflow| workflow.panel == WorkflowPanel::History)
    }
}

/// The run of HISTORY on a screen cell, as the list was last drawn.
fn run_at(workflow: &OpenWorkflow, column: u16, row: u16) -> Option<usize> {
    if workflow.panel != WorkflowPanel::History {
        return None;
    }
    let rows = workflow
        .panel_rows
        .filter(|rows| contains(Some(*rows), column, row))?;
    let run = workflow.panel_scroll + usize::from(row - rows.y) / RUN_ROWS;
    (run < workflow.runs.len()).then_some(run)
}
