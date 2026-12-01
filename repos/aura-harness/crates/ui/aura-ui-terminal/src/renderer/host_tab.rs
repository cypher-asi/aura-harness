//! The HOST tab and the footer's placement switch.
//!
//! The tab is an info document; a fact near its limit (`warn`) shows in
//! the accent, bar and value.
//!
//! ```text
//! boxd · aura-re36-3f9c
//! ● ready · up 2h 14m · sleeps in 4m
//!
//! MACHINE
//!   Region    fra
//!   Size      4 vCPU · 16.0 GiB · 100 GiB disk
//!
//! RESOURCES
//!   CPU       ████░░░░░░ 4 cores · 37% · load 1.20 0.90 0.40
//!
//! COST
//!   Now       €0.0500/h est.
//!
//! [ pull changes ]  [ sleep ]  [ move ]
//! ```
//!
//! A click on a button works it. Buttons that do not fit on one line go
//! on to the next.

use super::chrome::{pad_sides, Body};
use super::side_list::render_empty;
use crate::animation::shimmer_spans;
use crate::app::{
    switch_button, switch_label, switch_rect, HoverTarget, Pane, SideScope, SWITCH_GAP,
};
use crate::components::{Info, Value};
use crate::host::{HostAction, HostView, PlacementState, PlacementView};
use crate::{App, Theme};
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

/// The half circle of a move under way, a quarter turn at a time.
const MOVING_GLYPHS: [&str; 4] = ["◐", "◓", "◑", "◒"];

/// Frames each quarter of the half circle's turn shows.
const FRAMES_PER_QUARTER: usize = 3;

/// Take the switch's cells off the right of the footer `row` and draw it
/// there, lit as a button under the pointer. Returns the row left for the
/// status and stats.
pub(super) fn split_footer(frame: &mut Frame, row: Rect, app: &App, theme: &Theme) -> Rect {
    let state = app.placement();
    let label = switch_label(&state);
    let Some(rect) = switch_rect(row, &label) else {
        return row;
    };
    let lit = app.placement_switch_lit();
    if lit {
        let fill = Style::default().bg(theme.colors.surface_hover);
        frame.buffer_mut().set_style(switch_button(rect), fill);
    }
    let spans = switch_spans(&state, label, (app, lit), theme);
    frame.render_widget(Paragraph::new(Line::from(spans)), rect);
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

/// Every line of `view`, the agent's host or (in project scope) every
/// host of the project, for a body `width` columns wide.
fn host_lines(view: &HostView, project: bool, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut info = Info::new(width, theme).side_panel();
    info.title(&view.title);
    info.status(&view.status);
    if let Some(at) = &view.as_of {
        info.note(&format!("asleep · last known at {at}"));
    }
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
    info.into_lines()
}

/// Columns between two HOST buttons.
const BUTTON_GAP: &str = "  ";

/// Where a HOST button is drawn: its line among the button lines, then
/// its first column and width on that line.
type ButtonSpot = (usize, u16, u16);

/// The HOST buttons, `[ pull changes ]  [ sleep ]`, as many to a line as
/// fit in `width` columns, the one under the pointer shaded as a hovered
/// button. Returns the lines and where each button is on them.
fn button_lines(
    actions: &[HostAction],
    hovered: Option<usize>,
    width: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, Vec<ButtonSpot>) {
    let mut lines: Vec<Vec<Span<'static>>> = Vec::new();
    let mut spots = Vec::new();
    let mut column = 0;
    for (index, action) in actions.iter().enumerate() {
        let label = format!("[ {} ]", action.label());
        let label_width = label.chars().count();
        match lines.last_mut() {
            Some(spans) if column + BUTTON_GAP.len() + label_width <= width => {
                spans.push(Span::raw(BUTTON_GAP));
                column += BUTTON_GAP.len();
            }
            _ => {
                lines.push(Vec::new());
                column = 0;
            }
        }
        let style = if hovered == Some(index) {
            Style::default()
                .fg(theme.colors.foreground)
                .bg(theme.colors.surface_hover)
        } else {
            Style::default().fg(theme.colors.text)
        };
        let at = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
        spots.push((lines.len() - 1, at(column), at(label_width)));
        if let Some(spans) = lines.last_mut() {
            spans.push(Span::styled(label, style));
        }
        column += label_width;
    }
    (lines.into_iter().map(Line::from).collect(), spots)
}

/// The merge queue runners' rows, under their own heading, in the list
/// rows the PROJECT hosts use: the repository, then its machine, size,
/// state and costs.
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
        let detail = format!(
            "{machine}{} · {} · {} · {}",
            row.size, row.state, row.per_hour, row.today
        );
        info.item(&row.repo, Some(&detail));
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
    let Some(view) = app.host_view() else {
        render_empty(frame, inner, "Reading the host…", theme);
        return;
    };
    let body = Body::new(area, inner);
    let project = app.side_scope() == SideScope::Project;
    let actions = view.actions.clone();
    let mut lines = host_lines(view, project, body.text_width(), theme);
    let hovered = match app.hover() {
        Some(HoverTarget::HostButton(index)) => Some(index),
        _ => None,
    };
    let (buttons, spots) = button_lines(&actions, hovered, body.text_width(), theme);
    let top = lines.len() + 1;
    if !buttons.is_empty() {
        lines.push(Line::default());
        lines.extend(buttons);
    }
    let first = app.sync_host_scroll(lines.len(), body.visible());
    app.set_document_rows(Pane::Side, body.rows(), first);
    let text = pad_sides(body.rows());
    let areas = spots
        .into_iter()
        .zip(actions)
        .filter_map(|((line, x, width), action)| {
            let row = (top + line)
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
    body.draw_document(frame, lines, first, theme);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{HostAction, HostFact, HostRow, HostSection};
    use ratatui::style::Modifier;

    fn text(lines: &[Line<'_>]) -> Vec<String> {
        lines
            .iter()
            .map(|line| line.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    fn view() -> HostView {
        HostView {
            agent_id: "aa".into(),
            placement: PlacementView::Cloud,
            title: "boxd · aura-re36-3f9c".into(),
            status: "● ready".into(),
            sections: vec![HostSection {
                title: "RESOURCES".into(),
                facts: vec![
                    HostFact::new("Memory", "6.0 GiB of 16.0 GiB").with_percent(37.5),
                    HostFact::new("Disk", "91 GiB of 100 GiB").with_percent(91.0),
                ],
            }],
            actions: vec![HostAction::Pull, HostAction::Sleep],
            project: vec![HostRow {
                agent_id: "aa".into(),
                agent: "RE36".into(),
                host: "aura-re36-3f9c".into(),
                state: "ready".into(),
                per_hour: "€0.05/h".into(),
                total: "€0.12".into(),
                owner: Some("Alice".into()),
            }],
            runners: Vec::new(),
            project_total: Some("1 cloud machine".into()),
            as_of: None,
        }
    }

    #[test]
    fn the_runner_row_shows_each_state_and_its_costs() {
        use crate::host::RunnerRow;
        let theme = Theme::cyber();
        for state in [
            "starting",
            "landing",
            "idle",
            "hibernated",
            "fallback: the hub lands",
            "stopped: the hub lands",
        ] {
            let mut view = view();
            view.runners = vec![RunnerRow {
                repo: "cypher-asi/aura-harness".into(),
                machine: "aura-queue-1a2b3c4d".into(),
                size: "16x64".into(),
                state: state.into(),
                per_hour: "€0.94/h".into(),
                today: "€2.10 today".into(),
            }];
            view.actions.push(HostAction::StopRunner);
            let shown = text(&host_lines(&view, false, 140, &theme)).join("\n");
            assert!(shown.contains("MERGE QUEUE RUNNER"), "{shown}");
            assert!(shown.contains("cypher-asi/aura-harness"), "{shown}");
            let detail = format!("aura-queue-1a2b3c4d · 16x64 · {state} · €0.94/h · €2.10 today");
            assert!(shown.contains(&detail), "{state}: {shown}");
            let (buttons, _) = button_lines(&view.actions, None, 140, &theme);
            let buttons = text(&buttons).join("\n");
            assert!(buttons.contains("[ stop queue runner ]"), "{buttons}");
        }
        assert!(!text(&host_lines(&view(), false, 140, &theme))
            .join("\n")
            .contains("MERGE QUEUE RUNNER"));
    }

    #[test]
    fn a_near_full_use_and_its_bar_take_the_accent() {
        let theme = Theme::cyber();
        let lines = host_lines(&view(), false, 80, &theme);
        let title = &lines[0].spans[0];
        assert_eq!(title.style.fg, Some(theme.colors.list_primary));
        assert!(!title.style.add_modifier.contains(Modifier::BOLD));
        let disk = lines
            .iter()
            .find(|line| line.spans.iter().any(|span| span.content.contains("Disk")))
            .expect("the disk fact");
        let fg = |content: &str| {
            disk.spans
                .iter()
                .find(|span| span.content.as_ref() == content)
                .and_then(|span| span.style.fg)
        };
        assert_eq!(fg("██████████"), Some(theme.colors.success));
        assert_eq!(fg("91 GiB of 100 GiB"), Some(theme.colors.success));
    }

    /// The whole screen `app` draws at 160×40, a line per row.
    fn screen(app: &mut App) -> String {
        use ratatui::{backend::TestBackend, Terminal};

        let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
        terminal
            .draw(|frame| crate::renderer::render(frame, app, &Theme::cyber()))
            .unwrap();
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn a_long_view_scrolls_inside_a_scrollbar() {
        use crate::events::{AgentSummary, UiCommand};
        use crate::{PaneTab, SidePanelTab};

        let mut app = App::new();
        app.process_command(UiCommand::SetAgents(vec![AgentSummary {
            id: "aa".into(),
            name: "Lead".into(),
            ..AgentSummary::default()
        }]));
        app.process_command(UiCommand::SetActiveAgent("aa".into()));
        let mut long = view();
        long.sections = (0..12)
            .map(|n| HostSection {
                title: format!("SECTION {n}"),
                facts: vec![HostFact::new("Region", "fra")],
            })
            .collect();
        app.process_command(UiCommand::SetHost(Box::new(long)));
        app.select_pane_tab(PaneTab::Side(SidePanelTab::Host));
        let all = screen(&mut app);
        assert!(all.contains("boxd · aura-re36-3f9c"), "{all}");
        assert!(
            !all.contains("⇧←→ tabs"),
            "no tab spells out its keys: {all}"
        );
        assert!(all.contains('┃'), "the scrollbar's thumb: {all}");
        assert!(!all.contains("[ pull changes ]"), "the buttons are below");

        let side = app.areas.sandbox.expect("the side panel");
        for _ in 0..40 {
            app.handle_mouse(crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: side.x + 2,
                row: side.y + 3,
                modifiers: crossterm::event::KeyModifiers::NONE,
            });
        }
        let all = screen(&mut app);
        assert!(all.contains("[ pull changes ]"), "{all}");
        assert!(!all.contains("boxd · aura-re36-3f9c"), "{all}");
    }

    #[test]
    fn a_view_lists_its_sections_bars_and_buttons() {
        let view = view();
        let lines = text(&host_lines(&view, false, 80, &Theme::default()));
        assert_eq!(lines[0], "boxd · aura-re36-3f9c");
        assert!(lines.iter().any(|l| l == "RESOURCES"));
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Memory    ████░░░░░░ 6.0 GiB of 16.0 GiB")),
            "{lines:?}"
        );
        let theme = Theme::default();
        let (buttons, spots) = button_lines(&view.actions, None, 80, &theme);
        assert_eq!(text(&buttons), ["[ pull changes ]  [ sleep ]"]);
        assert_eq!(spots, [(0, 0, 16), (0, 18, 9)]);
        let (buttons, spots) = button_lines(&view.actions, None, 20, &theme);
        assert_eq!(
            text(&buttons),
            ["[ pull changes ]", "[ sleep ]"],
            "a button that does not fit goes on the next line"
        );
        assert_eq!(spots, [(0, 0, 16), (1, 0, 9)]);
        assert!(
            !lines.iter().any(|l| l == "PROJECT"),
            "project rows only in project scope"
        );
        let project = text(&host_lines(&view, true, 80, &Theme::default()));
        assert!(
            project
                .iter()
                .any(|l| l.contains("RE36  aura-re36-3f9c · ready · €0.05/h · €0.12 · Alice")),
            "{project:?}"
        );
    }
}
