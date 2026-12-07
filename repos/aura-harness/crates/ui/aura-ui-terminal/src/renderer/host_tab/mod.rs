//! The HOST tab and the footer's placement switch.
//!
//! The tab is an info document; a fact near its limit (`warn`) shows in
//! the accent, bar and value.
//!
//! ```text
//! boxd · aura-re36-3f9c
//! ● ready · up 2h 14m · sleeps in 4m
//!
//!   MACHINE
//!   Region    fra
//!   Size      4 vCPU · 16.0 GiB · 100 GiB disk
//!   RESOURCES
//!   CPU       ████░░░░░░ 4 cores · 37% · load 1.20 0.90 0.40
//!   COST
//!   Now       €0.0500/h est.
//!  pull changes   sleep   move
//! ```
//!
//! Sections are headed as the side panel's lists head theirs
//! ([`Info::list_headings`]): capitals in the secondary gray, in the
//! facts' column, with no blank row between one section and the next.
//! The actions are small [`crate::components::Button`]s right under the
//! last section, each label in that column. A click on a button works
//! it. Buttons that do not fit on one line go on to the next.

use super::chrome::{pad_sides, Body};
use super::host_links::{link_areas, link_section};
use super::side_list::render_empty;
use crate::animation::shimmer_spans;
use crate::app::{
    padded_button, switch_label, switch_rect, HoverTarget, Pane, SideScope, SWITCH_GAP,
};
use crate::components::{Button, ButtonContent, Info, Value};
use crate::design::ButtonSize;
use crate::host::{HostAction, HostView, PlacementState, PlacementView};
use crate::{App, PaneTab, SidePanelTab, Theme};
use aura_ui_widgets::zui_look::cell_lines;
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    Frame,
};

/// The half circle of a move under way, a quarter turn at a time.
const MOVING_GLYPHS: [&str; 4] = ["◐", "◓", "◑", "◒"];

/// Frames each quarter of the half circle's turn shows.
const FRAMES_PER_QUARTER: usize = 3;

/// Take the switch's cells off the right of the footer `row` and draw it
/// there, lit as a button under the pointer: a text button, so a
/// front end that draws pixels lights it as the icon buttons. Returns
/// the row left for the status and stats.
pub(super) fn split_footer(frame: &mut Frame, row: Rect, app: &App, theme: &Theme) -> Rect {
    let state = app.placement();
    let label = switch_label(&state, app.host_icons());
    let Some(rect) = switch_rect(row, &label) else {
        return row;
    };
    let lit = app.placement_switch_lit();
    let button = padded_button(rect);
    if lit {
        let fill = Style::default().bg(theme.colors.surface_hover);
        cell_lines::ground(frame.buffer_mut(), button, fill);
    }
    // Marked as the small button with words its padded cells are, so a
    // front end that draws pixels lights it as every text button. Before
    // the label, so a sweep's own mark on it wins while it runs.
    let mark = Button::new(ButtonContent::Label(label.clone()), ButtonSize::Small);
    cell_lines::ground(frame.buffer_mut(), button, mark.marked(Style::default()));
    let spans = switch_spans(&state, label, (app, lit), theme);
    cell_lines::paragraph(frame.buffer_mut(), rect, Line::from(spans), (0, false));
    Rect {
        width: row.width.saturating_sub(rect.width + SWITCH_GAP),
        ..row
    }
}

/// The switch's `label` for `state`. While a move runs its half circle
/// turns and a band of light crosses its text, as on the chat's working
/// line; once it lands one band of the accent crosses the new label. Lit,
/// the label reads in the foreground.
fn switch_spans(
    state: &PlacementState,
    label: String,
    (app, lit): (&App, bool),
    theme: &Theme,
) -> Vec<Span<'static>> {
    let colors = &theme.colors;
    let frame = theme.animate_spinners.then(|| app.animation_frame());
    if let Some(moving) = &state.moving {
        let Some(frame) = frame else {
            return vec![Span::styled(label, Style::default().fg(colors.success))];
        };
        let glyph = MOVING_GLYPHS[(frame / FRAMES_PER_QUARTER) % MOVING_GLYPHS.len()];
        let mut spans = vec![Span::styled(
            format!("{glyph} "),
            Style::default().fg(colors.success),
        )];
        spans.extend(shimmer_spans(
            moving,
            frame,
            Style::default(),
            (colors.muted, colors.foreground),
        ));
        return spans;
    }
    let color = match (lit, state.placement) {
        (true, _) => colors.foreground,
        (false, PlacementView::Cloud) => colors.primary,
        (false, PlacementView::Local) => colors.muted,
    };
    match app.switch_sweep().filter(|_| frame.is_some()) {
        Some(step) => shimmer_spans(&label, step, Style::default(), (color, colors.success)),
        None => vec![Span::styled(label, Style::default().fg(color))],
    }
}

/// The document of `view`, the agent's host or (in project scope) every
/// host of the project, for a body `width` columns wide, up to its
/// buttons; with each preview link's line and URL, the one at
/// `hovered_link` underlined.
fn host_info<'t>(
    view: &HostView,
    project: bool,
    (width, hovered_link): (usize, Option<usize>),
    theme: &'t Theme,
) -> (Info<'t>, Vec<(usize, String)>) {
    let mut info = Info::new(width, theme).side_panel().list_headings();
    info.title(&view.title);
    info.status(&view.status);
    if let Some(at) = &view.as_of {
        info.note(&format!("asleep · last known at {at}"));
    }
    let links = link_section(&mut info, view, hovered_link);
    if project && !view.project.is_empty() {
        info.section("PROJECT", None);
        for row in &view.project {
            let cost = if row.per_hour.is_empty() {
                String::new()
            } else {
                format!(" · {} · {}", row.per_hour, row.total)
            };
            let owner = row
                .owner
                .as_ref()
                .map(|owner| format!(" · {owner}"))
                .unwrap_or_default();
            let detail = format!("{} · {}{cost}{owner}", row.host, row.state);
            info.item(&row.agent, Some(&detail));
        }
        if let Some(total) = &view.project_total {
            info.item(total, None);
        }
    }
    runner_lines(&mut info, &view.runners);
    for section in &view.sections {
        info.section(&section.title, None);
        for fact in &section.facts {
            let kind = Value::flag_if(fact.warn);
            match fact.percent {
                Some(percent) => info.bar(&fact.label, percent, &fact.value, kind),
                None => info.fact(&fact.label, &fact.value, kind),
            }
        }
    }
    (info, links)
}

/// The HOST buttons, ` pull changes   sleep `, by label, the one
/// under the pointer `hovered`.
fn buttons(actions: &[HostAction], hovered: Option<usize>) -> Vec<(&'static str, bool)> {
    let buttons = actions.iter().enumerate();
    let buttons = buttons.map(|(index, action)| (action.label(), hovered == Some(index)));
    buttons.collect()
}

/// The merge queue runners' rows, under their own heading, in the list
/// rows the PROJECT hosts use: its merge-runner instance's code and the
/// repository, then its machine, size, state, build and costs.
fn runner_lines(info: &mut Info, runners: &[crate::host::RunnerRow]) {
    if runners.is_empty() {
        return;
    }
    info.section("MERGE QUEUE RUNNER", None);
    for row in runners {
        let machine = if row.machine.is_empty() {
            String::new()
        } else {
            format!("{} · ", row.machine)
        };
        let build = if row.build.is_empty() {
            String::new()
        } else {
            format!(" · {}", row.build)
        };
        let detail = format!(
            "{machine}{} · {}{build} · {} · {}",
            row.size, row.state, row.per_hour, row.today
        );
        let name = if row.code.is_empty() {
            row.repo.clone()
        } else {
            format!("{} {}", row.code, row.repo)
        };
        info.item(&name, Some(&detail));
    }
}

/// Draw the HOST tab into `inner`, the body below the tab bar of the
/// panel bordered by `area`.
pub(super) fn render_host(
    frame: &mut Frame,
    area: Rect,
    inner: Rect,
    app: &mut App,
    theme: &Theme,
) {
    app.set_host_buttons(Vec::new());
    app.set_host_links(Vec::new());
    if app.host_view().is_none() {
        render_empty(frame, inner, "Reading the host…", theme);
        return;
    }
    let body = Body::document(app, area, inner);
    let Some(view) = app.host_view() else {
        return;
    };
    let project = app.side_scope() == SideScope::Project;
    let actions = view.actions.clone();
    let (hovered, hovered_link) = match app.hover() {
        Some(HoverTarget::HostButton(index)) => (Some(index), None),
        Some(HoverTarget::HostLink(index)) => (None, Some(index)),
        _ => (None, None),
    };
    let (mut info, links) = host_info(view, project, (body.text_width(), hovered_link), theme);
    let spots = info.buttons(&buttons(&actions, hovered));
    let (lines, doc) = info.into_parts();
    let first = app.sync_host_scroll(lines.len(), body.visible());
    app.set_document_rows(Pane::Side, body.rows(), first);
    let text = pad_sides(body.rows());
    let areas = spots
        .into_iter()
        .zip(actions)
        .filter_map(|((line, x, width), action)| {
            let row = line
                .checked_sub(first)
                .filter(|&row| row < body.visible())?;
            let y = text.y + u16::try_from(row).ok()?;
            (x < text.width).then(|| {
                (
                    Rect::new(text.x + x, y, width.min(text.width - x), 1),
                    action,
                )
            })
        });
    app.set_host_buttons(areas.collect());
    app.set_host_links(link_areas(links, first, body.visible(), text));
    let tab = PaneTab::Side(SidePanelTab::Host);
    body.draw_doc(frame, app, (tab, first), (lines, doc), theme);
}

#[cfg(test)]
mod tests;
