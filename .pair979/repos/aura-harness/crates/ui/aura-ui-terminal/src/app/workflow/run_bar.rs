//! The open workflow's run bar, on the canvas's top row: how its newest
//! run stands and a button to run it, or to stop the run going.
//!
//! - Run sends `WorkflowRequest::RunNow` and says "Starting…" until the
//!   core's `RunChanged` brings the run; the canvas then shows that run's
//!   node statuses live as its steps change.
//! - While the newest run is going the button is Stop, which sends
//!   `WorkflowRequest::CancelRun` for it.
//! - A start the core refuses (a graph that can't run yet, say) says
//!   "Failed", with the core's reason as the workflow's notice.
//!
//! The renderer draws the bar (`renderer/workflow_run_bar.rs`) and
//! records where its button went, for the pointer.

use super::{App, OpenWorkflow};
use crate::canvas::{Run, RunStatus};
use crate::events::{UiEvent, WorkflowRequest};
use crate::Theme;
use aura_core_workflows::RunId;
use aura_ui::icon::Icon;
use ratatui::layout::Rect;
use ratatui::style::Color;

/// Where asking for a run stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum RunStart {
    /// Nothing asked, or the run asked for came
    #[default]
    Idle,
    /// RunNow sent, its run not come yet
    Requested,
    /// The core refused to start it
    Refused,
}

/// The run bar's state between frames.
#[derive(Debug, Clone, Default)]
pub(crate) struct RunBar {
    /// The button's cells as drawn last
    pub button: Option<Rect>,
    /// Whether the pointer is over the button
    pub hovered: bool,
    pub start: RunStart,
}

/// What the bar says of the workflow's runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunState {
    Starting,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl RunState {
    #[must_use]
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Starting => "Starting\u{2026}",
            Self::Running => "Running",
            Self::Succeeded => "Succeeded",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
        }
    }

    /// The run status it looks like, for its icon and color.
    const fn status(self) -> RunStatus {
        match self {
            Self::Starting => RunStatus::Pending,
            Self::Running => RunStatus::Running,
            Self::Succeeded => RunStatus::Ok,
            Self::Failed => RunStatus::Failed,
            Self::Cancelled => RunStatus::Cancelled,
        }
    }

    #[must_use]
    pub(crate) const fn icon(self) -> Icon {
        self.status().icon()
    }

    #[must_use]
    pub(crate) const fn color(self, theme: &Theme) -> Color {
        self.status().color(theme)
    }
}

impl OpenWorkflow {
    /// What the bar says: a start asked for or refused, else how the
    /// newest run stands; `None` before any run.
    #[must_use]
    pub(crate) fn run_state(&self) -> Option<RunState> {
        match self.tools.run_bar.start {
            RunStart::Requested => return Some(RunState::Starting),
            RunStart::Refused => return Some(RunState::Failed),
            RunStart::Idle => {}
        }
        Some(match self.runs.first()?.status {
            RunStatus::Pending => RunState::Starting,
            RunStatus::Running => RunState::Running,
            RunStatus::Ok => RunState::Succeeded,
            RunStatus::Failed => RunState::Failed,
            RunStatus::Cancelled => RunState::Cancelled,
        })
    }

    /// The newest run while it is going: what Stop cancels.
    #[must_use]
    pub(crate) fn going_run(&self) -> Option<&Run> {
        self.runs
            .first()
            .filter(|run| matches!(run.status, RunStatus::Pending | RunStatus::Running))
    }
}

impl App {
    /// The pointer moved to screen cell `(column, row)`: light the
    /// button under it. Returns whether it is over the button.
    pub(super) fn point_run_bar(&mut self, column: u16, row: u16) -> bool {
        let Some(bar) = self.workflow.as_mut().map(|w| &mut w.tools.run_bar) else {
            return false;
        };
        bar.hovered = crate::app::contains(bar.button, column, row);
        bar.hovered
    }

    /// A left press at screen cell `(column, row)`: Run or Stop when it
    /// is on the button. Returns whether it was.
    pub(super) fn press_run_bar(&mut self, column: u16, row: u16) -> bool {
        let Some(workflow) = self.workflow.as_ref() else {
            return false;
        };
        if !crate::app::contains(workflow.tools.run_bar.button, column, row) {
            return false;
        }
        match workflow.going_run().map(|run| run.id.clone()) {
            Some(run) => self.cancel_workflow_run(&run),
            None => self.start_workflow_run(),
        }
        self.ticks.redraw = true;
        true
    }

    /// Ask the core to run the open workflow now, and say so.
    fn start_workflow_run(&mut self) {
        if self.open_workflow_base().is_none() {
            return;
        }
        self.run_open_workflow();
        if let Some(workflow) = self.workflow.as_mut() {
            workflow.tools.run_bar.start = RunStart::Requested;
            workflow.notice = None;
        }
    }

    /// Ask the core to stop run `run`.
    fn cancel_workflow_run(&mut self, run: &str) {
        if let Ok(run) = RunId::new(run) {
            self.try_send_event(UiEvent::WorkflowRequest(WorkflowRequest::CancelRun(run)));
        }
    }
}

/// A run of `workflow` came from the core, `fresh` when it is new: the
/// one asked for ends "Starting…", and the canvas shows it.
pub(super) fn run_arrived(workflow: &mut OpenWorkflow, fresh: bool) {
    if fresh {
        workflow.selected_run = 0;
    }
    if fresh || workflow.tools.run_bar.start == RunStart::Requested {
        workflow.tools.run_bar.start = RunStart::Idle;
    }
}

/// The core refused a request about `workflow`: a start asked for failed.
pub(super) fn start_refused(workflow: &mut OpenWorkflow) {
    if workflow.tools.run_bar.start == RunStart::Requested {
        workflow.tools.run_bar.start = RunStart::Refused;
    }
}
