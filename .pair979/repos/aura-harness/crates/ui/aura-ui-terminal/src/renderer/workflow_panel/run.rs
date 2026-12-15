//! A run's detail, in HISTORY: a button back to the runs, then how the
//! run went and each step it took, in the order they ran, as an [`Info`]
//! document like HOST's and INFO's.
//!
//! ```text
//!  ← History
//!   RUN
//!   Outcome     failed
//!   Started     09:00 · 3 hours ago
//!   Ended       09:02
//!   Duration    2m 05s
//!   Started by  schedule
//!   Run         r2
//!   STEPS
//!   ✓  RUS12 rust-engineer  1m 05s
//!   In          the PR list
//!   Out         2 reviews
//!   Open chat
//! ```
//!
//! Each step's `Open chat` opens the agent that ran it. Steps not yet sent
//! say so until the core sends them. A run's cost is not in the panel's
//! runs, so it is not shown.

use super::{ago, draw_document, link_hovered, now_ms, outcome, outcome_word, when, DocLink};
use crate::app::{OpenWorkflow, PanelLink, WorkflowTab};
use crate::canvas::term::title;
use crate::canvas::{duration, Run, RunStatus, RunStep};
use crate::components::{Button, ButtonContent, Info, Value};
use crate::design::ButtonSize;
use crate::renderer::chrome::Body;
use crate::renderer::side_list::render_empty;
use crate::renderer::text::display_width;
use crate::{App, Icon, Theme};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::{layout::Rect, Frame};

/// What a step's link to its agent's chat says.
pub(in crate::renderer) const OPEN_CHAT: &str = "Open chat";

/// What the back button says, after its arrow.
pub(in crate::renderer) const BACK: &str = "History";

/// The column a document's facts start in, where the back button's label
/// starts too.
const ITEM_COLUMN: u16 = 2;

/// Columns of the facts' labels: `Started by` and a space.
const LABELS: usize = 12;

/// The most columns a step's name takes: its agent's code and its node's
/// title. The names are as wide as the longest under that.
const STEP_NAME: usize = 24;

/// Draw run `run`'s detail into `inner`, the body below the tab bar of the
/// panel bordered by `area`.
pub(super) fn render_run(
    frame: &mut Frame,
    (area, inner): (Rect, Rect),
    (app, run): (&mut App, usize),
    theme: &Theme,
) {
    let body = Body::document(app, area, inner);
    let Some(workflow) = app.open_workflow_state() else {
        return;
    };
    let Some(shown) = workflow.runs.get(run) else {
        render_empty(frame, inner, "This run is no longer listed.", theme);
        return;
    };
    let mut info = Info::new(body.text_width(), theme)
        .side_panel()
        .list_headings()
        .label_width(LABELS);
    let mut links = vec![back_button(&mut info, app, theme)];
    let now = now_ms();
    run_facts(&mut info, shown, now);
    steps(&mut info, (workflow, shown, now), (app, &mut links), theme);
    let tab = WorkflowTab::History;
    draw_document(frame, (&body, app), (tab, info, links), theme);
}

/// The STEPS section: each step in the order it ran, with a link to the
/// agent that ran it, added to `links`.
fn steps(
    info: &mut Info<'_>,
    (workflow, shown, now): (&OpenWorkflow, &Run, u64),
    (app, links): (&App, &mut Vec<DocLink>),
    theme: &Theme,
) {
    info.section("STEPS", None);
    if shown.steps.is_empty() {
        let loading = shown.needs_log() && workflow.base.is_some();
        if loading {
            info.text("Loading its steps\u{2026}", Value::Quiet);
        } else {
            info.none();
        }
    }
    let titles = |step: &RunStep| {
        let node = workflow.editor.graph().node(&step.node);
        node.map_or_else(|| step.node.clone(), title)
    };
    let names: Vec<String> = (shown.steps.iter())
        .map(|step| format!("{} {}", step.agent_code, titles(step)))
        .collect();
    let name_width = names.iter().map(|name| display_width(name)).max();
    let name_width = name_width.unwrap_or(0).min(STEP_NAME);
    for (step, name) in shown.steps.iter().zip(&names) {
        step_lines(info, (step, (name, name_width), now), app, theme);
        if step.agent_id.is_empty() {
            continue;
        }
        let hovered = link_hovered(app, links.len());
        let line = info.link(OPEN_CHAT, hovered);
        let link = PanelLink::Agent(step.agent_id.clone());
        links.push((line, ITEM_COLUMN, width_of(OPEN_CHAT), link));
    }
}

/// The button back to the runs, `← History`, a small button on a line
/// of its own. Returns its place, the panel's first link.
fn back_button(info: &mut Info<'_>, app: &App, theme: &Theme) -> DocLink {
    let content = ButtonContent::IconLabel(Icon::Back, BACK.to_owned());
    let button = Button::new(content, ButtonSize::Small).with_hover(link_hovered(app, 0));
    let padding = u16::try_from(ButtonSize::Small.padding()).unwrap_or(0);
    let lead = ITEM_COLUMN.saturating_sub(padding);
    info.verbatim([Line::from(vec![
        Span::raw(" ".repeat(usize::from(lead))),
        button.span(theme, app.host_icons(), Style::default()),
    ])]);
    let width = u16::try_from(button.width()).unwrap_or(u16::MAX);
    let line = info.line_count().saturating_sub(1);
    (line, lead, width, PanelLink::Back)
}

/// The RUN section: how it came out, when it started and ended, how long
/// it took, what started it and its id.
fn run_facts(info: &mut Info<'_>, run: &Run, now: u64) {
    let word = outcome_word(run.status);
    info.section("RUN", None);
    let kind = if run.status == RunStatus::Failed {
        Value::Error
    } else {
        Value::Plain
    };
    info.fact("Outcome", word, kind);
    let started = format!(
        "{} \u{b7} {}",
        when(run.started_ms),
        ago(run.started_ms, now)
    );
    info.fact("Started", &started, Value::Plain);
    match run.ended_ms {
        Some(ended) => info.fact("Ended", &when(ended), Value::Plain),
        None => info.fact("Ended", "running", Value::Quiet),
    }
    info.fact("Duration", &duration(run.seconds(now)), Value::Plain);
    info.fact("Started by", &run.ignition, Value::Plain);
    info.fact("Run", &run.id, Value::Quiet);
}

/// A step: its outcome icon, its agent's code and its node, and how long
/// it took; then what it was given and what it gave, an error in red.
fn step_lines(
    info: &mut Info<'_>,
    (step, name, now): (&RunStep, (&str, usize), u64),
    app: &App,
    theme: &Theme,
) {
    let (icon, _, color) = outcome(step.status, theme);
    // The icon column is two columns wide, as a list row's.
    let glyph = format!("{} ", icon.glyph(app.host_icons()));
    let glyph = if display_width(&glyph) > 2 {
        glyph.trim_end().to_owned()
    } else {
        glyph
    };
    let took = step.ended_ms.unwrap_or(now).saturating_sub(step.started_ms) / 1000;
    info.marked((&glyph, color), name, &duration(took));
    info.fact("In", &step.inputs, Value::Plain);
    let out = if step.status == RunStatus::Failed || step.outputs.starts_with("error:") {
        Value::Error
    } else {
        Value::Plain
    };
    info.fact("Out", &step.outputs, out);
}

fn width_of(text: &str) -> u16 {
    u16::try_from(display_width(text)).unwrap_or(u16::MAX)
}
