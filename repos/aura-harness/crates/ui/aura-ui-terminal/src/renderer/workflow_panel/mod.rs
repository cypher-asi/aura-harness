//! An open workflow's right-hand panel: a standard side panel, its header
//! bar of labelled tabs over the tab's body, as the agent's and the
//! channel's side panels are drawn.
//!
//! ```text
//! │ HISTORY │  NODE   │
//!  ✓  schedule                2m 05s
//!     09:00 · succeeded
//!  ✗  webhook                    12s
//!     01-02 18:40 · failed
//! ```
//!
//! - **HISTORY** ([`history`]) lists the runs, newest first, a list item
//!   of two rows each; a run opens its detail ([`run`]) in the same tab,
//!   with a button back to the runs.
//! - **NODE** ([`node`]) is the settings of the node selected on the
//!   canvas, and a webhook ignition's URL and secret.
//!
//! Every icon is one of the kit's ([`Icon`]): a run's or a step's outcome
//! ([`outcome`]) and the back button's arrow. The tabs are labelled and
//! the empty states are words.

mod history;
mod node;
mod run;

use super::chrome::{render_body_block, Body};
use super::header::{self, HostTab, PanelHeader};
use super::tabs::Tabs;
use crate::app::{HoverTarget, Pane, PaneTab, WorkflowPanel, WorkflowTab};
use crate::canvas::RunStatus;
use crate::components::Info;
use crate::{App, Icon, Theme};
use chrono::{Local, TimeZone};
use ratatui::{layout::Rect, style::Color, Frame};

#[cfg(test)]
pub(super) use history::NO_RUNS;
#[cfg(test)]
pub(super) use node::{COPY_SECRET, NO_NODE, REGENERATE_SECRET, SHOWN_ONCE};
#[cfg(test)]
pub(super) use run::{BACK, OPEN_CHAT};

impl HostTab for WorkflowTab {
    fn pane_tab(self) -> Option<PaneTab> {
        Some(PaneTab::Workflow(self))
    }
}

/// Draw the open workflow's panel into the right column's `area`: its tab
/// bar, then the tab. Returns whether one is open.
pub(super) fn render_workflow_panel(
    frame: &mut Frame,
    area: Rect,
    app: &mut App,
    theme: &Theme,
) -> bool {
    let Some(view) = app.open_workflow_state().map(|workflow| workflow.panel) else {
        return false;
    };
    let (bar, below) = header::split(area, app.host_chrome());
    let header = workflow_header(app, bar);
    header::show(frame, app, (Pane::Side, area, bar), &header, theme);
    if let Some(workflow) = app.open_workflow_mut() {
        // Each tab records what it draws for the pointer.
        workflow.links.clear();
        workflow.panel_rows = None;
    }
    let Some(inner) = render_body_block(frame, below, header.hosted, theme) else {
        return true;
    };
    match view {
        WorkflowPanel::History => history::render_history(frame, (below, inner), app, theme),
        WorkflowPanel::Log { run } => run::render_run(frame, (below, inner), (app, run), theme),
        WorkflowPanel::Settings => node::render_node(frame, (below, inner), app, theme),
    }
    true
}

/// The panel's header in `bar`: HISTORY and NODE, the shown one lit.
/// Where they fell is recorded for the pointer when the grid draws them.
fn workflow_header(app: &mut App, bar: Rect) -> PanelHeader<'static, WorkflowTab> {
    let hosted = app.host_chrome();
    let hovered = match app.hover() {
        Some(HoverTarget::WorkflowTab(tab)) => Some(tab),
        _ => None,
    };
    let active = app.workflow_tab();
    if let Some(workflow) = app.open_workflow_mut() {
        workflow.tabs_area = (!hosted).then_some(bar);
    }
    PanelHeader {
        tabs: Tabs::new(WorkflowTab::layout(bar.width), active, hovered),
        title: None,
        info: None,
        close: None,
        expand: None,
        scope: None,
        hosted,
    }
}

/// How a run or a step came out: the kit's icon for it, the word for it,
/// and the shared status color it is drawn in.
pub(super) fn outcome(status: RunStatus, theme: &Theme) -> (Icon, &'static str, Color) {
    let icon = match status {
        RunStatus::Ok => Icon::Succeeded,
        RunStatus::Failed => Icon::Failed,
        RunStatus::Running => Icon::Running,
        RunStatus::Pending => Icon::Pending,
        RunStatus::Cancelled => Icon::Cancelled,
    };
    (icon, outcome_word(status), status.dot().color(theme))
}

/// The word for how a run or a step came out.
pub(super) const fn outcome_word(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Ok => "succeeded",
        other => other.label(),
    }
}

/// The time now, in Unix milliseconds.
pub(super) fn now_ms() -> u64 {
    u64::try_from(Local::now().timestamp_millis()).unwrap_or(0)
}

/// When `ms` was, as the shared relative time says it.
pub(super) fn ago(ms: u64, now_ms: u64) -> String {
    let at = |ms: u64| {
        Local
            .timestamp_millis_opt(i64::try_from(ms).unwrap_or(0))
            .single()
    };
    match (at(ms), at(now_ms)) {
        (Some(then), Some(now)) => crate::components::relative_time(&then, &now),
        _ => String::new(),
    }
}

/// `at_ms` in local time: `HH:MM` today, `MM-DD HH:MM` before.
pub(super) fn when(at_ms: u64) -> String {
    super::channel_history::compact_time(at_ms)
}

/// A link's or a button's place in a document: its line, its first
/// column inside the side padding, its width and what it does.
type DocLink = (usize, u16, u16, crate::app::PanelLink);

/// `links` on screen, the document's line `first` on the top of `rows`:
/// each one's cells, or none when it is scrolled out of sight. Every link
/// keeps its place, which is how the pointer names it.
fn place_links(
    links: Vec<DocLink>,
    (rows, first): (Rect, usize),
) -> Vec<(Rect, crate::app::PanelLink)> {
    let text = super::chrome::pad_sides(rows);
    let visible = usize::from(rows.height);
    links
        .into_iter()
        .map(|(line, x, width, link)| {
            let row = line.checked_sub(first).filter(|&row| row < visible);
            let at = row.and_then(|row| {
                let y = text.y + u16::try_from(row).ok()?;
                (x < text.width).then(|| Rect::new(text.x + x, y, width.min(text.width - x), 1))
            });
            (at.unwrap_or_default(), link)
        })
        .collect()
}

/// Draw `info`, what `tab` shows, in `body`, from the line the panel is
/// scrolled to (kept inside it), and record its `links` and rows for the
/// pointer and the document for a front end that draws the panels.
fn draw_document(
    frame: &mut Frame,
    (body, app): (&Body, &mut App),
    (tab, info, links): (WorkflowTab, Info<'_>, Vec<DocLink>),
    theme: &Theme,
) {
    let (lines, doc) = info.into_parts();
    let Some(workflow) = app.open_workflow_mut() else {
        return;
    };
    let first = workflow
        .panel_scroll
        .min(lines.len().saturating_sub(body.visible()));
    workflow.panel_scroll = first;
    workflow.panel_rows = Some(body.rows());
    workflow.links = place_links(links, (body.rows(), first));
    app.set_document_rows(Pane::Side, body.rows(), first);
    let tab = PaneTab::Workflow(tab);
    body.draw_doc(frame, app, (tab, first), (lines, doc), theme);
}

/// Whether link `index` of the panel is under the pointer.
fn link_hovered(app: &App, index: usize) -> bool {
    app.hover() == Some(HoverTarget::WorkflowLink(index))
}
