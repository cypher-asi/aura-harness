//! The agents panel's BENCH tab: every benchmark, newest first, and
//! "+ New bench" pinned to the bottom row. Each item takes two rows, as a
//! channel's MEMBERS does: the status dot in the icon column, the name,
//! a muted fold arrow when it has agents to unfold, and a short id at the
//! right; then, in gray under the name, what it compares, its result and
//! when it ran (see [`detail`]).
//!
//! ```text
//! ●  fix the parser ▾                     #3
//!    gate vs opus-5-5 · A 3–1 B · 2 h ago
//!    ├── A · gate                          A
//!    │   1/2 runs · checks 1/1
//!    │   └── a-1 · fix the parser        a-1
//!    │       ✓ check · $0.41 · 3 h ago
//!    └── B · opus-5-5                      B
//!        2/2 runs
//!
//! +  New bench
//! ```
//!
//! A benchmark's dot is the shared `StatusDot`: queued until a run
//! starts, busy while runs go, done, failed when a run errored or failed
//! its check, off once stopped. Unfolded, its agents hang from its name as
//! the projects list hangs spawns, each on two rows too: an arm's (its
//! letter at the right), a run (its name there, the spinner while it
//! works) and the agents a run spawned, muted. Nothing is bold.
//!
//! The whole two-row item is one row of the list: the keys, the wheel,
//! the pointer and the highlight move by item (`BENCH_ROWS`). What an
//! item shows, a benchmark's numbers, an agent's chat or the form, is in
//! the chat panel. While the panel is focused the keyboard's item is
//! lit; otherwise the item of what the chat panel shows is.

mod detail;
mod label;
#[cfg(test)]
mod tests;

use super::projects::{spawn_guides_below, status_guides};
use super::{draw_list, split_pinned_items, working_icon};
use crate::app::{AgentRowEnd, BenchAgent, BenchRow, HoverTarget, PanelFocus, BENCH_ROWS};
use crate::components::{
    cell_style, detail_row, list_row, tree_row, CellState, RowBadge, StatusIcon,
};
use crate::renderer::chrome::ScrollView;
use crate::renderer::side_list::empty_line;
use crate::{App, Theme};
use chrono::{DateTime, Local};
use ratatui::{layout::Rect, style::Style, text::Line, Frame};

/// Columns kept for the short id at a row's right end.
const CODE_WIDTH: usize = 4;

/// Draw the BENCH tab into `body`, the inside of the panel bordered by
/// `area`.
pub(super) fn render_bench(
    frame: &mut Frame,
    area: Rect,
    body: Rect,
    app: &mut App,
    theme: &Theme,
) {
    let is_focused = app.focus() == PanelFocus::Swarm;
    let (rows_area, bottom_row) = split_pinned_items(app, area, body, BENCH_ROWS);
    let visible = usize::from(rows_area.height);
    app.set_bench_rows_area(rows_area);
    app.set_new_bench_area(bottom_row);
    // A panel too short for an item's two rows still shows its name.
    app.sync_bench_list_scroll((visible / BENCH_ROWS).max(1));

    let width = usize::from(body.width);
    let lit = if is_focused {
        Some(app.selected_bench())
    } else {
        app.shown_bench_row()
    };
    let first = app.bench_list_scroll();
    let now = Local::now();
    let rows = app.bench_rows();
    let new_bench = rows.len() - 1;
    let lines_of = |index: usize| {
        let state = row_state(app, index, lit == Some(index));
        item_lines(app, width, rows[index], (state, &now), theme)
    };
    let lines: Vec<Line> = if new_bench == 0 {
        let text = if app.bench().loaded() {
            "No benchmarks yet."
        } else {
            "Loading…"
        };
        vec![empty_line(text, body.width, theme)]
    } else {
        (first..new_bench)
            .flat_map(lines_of)
            .take(visible)
            .collect()
    };
    let new_state = row_state(app, new_bench, lit == Some(new_bench));
    let pinned = Some((bottom_row, new_bench_line(width, new_state, theme)));

    let view = ScrollView {
        total: new_bench * BENCH_ROWS,
        visible,
        first: first * BENCH_ROWS,
    };
    draw_list(
        frame,
        (area, rows_area),
        lines,
        pinned,
        view,
        theme,
        is_focused,
    );
}

/// Whether row `index` is lit, by the keyboard or as what the chat panel
/// shows, or under the pointer.
fn row_state(app: &App, index: usize, selected: bool) -> CellState {
    let hovered = app.hover() == Some(HoverTarget::BenchRow(index));
    CellState::of(selected, hovered)
}

/// `+  New bench`, the one item on a single row.
fn new_bench_line<'a>(width: usize, state: CellState, theme: &Theme) -> Line<'a> {
    let cell = cell_style(theme, state, Style::default().fg(theme.colors.muted));
    let icon = StatusIcon::new("+", cell.text.fg.unwrap_or(theme.colors.muted));
    list_row(width, 0, icon, "New bench", cell, None)
}

/// An item's two rows.
fn item_lines<'a>(
    app: &App,
    width: usize,
    row: BenchRow,
    (state, now): (CellState, &DateTime<Local>),
    theme: &Theme,
) -> Vec<Line<'a>> {
    match row {
        BenchRow::Bench(index) => bench_lines(app, width, index, (state, now), theme).into(),
        BenchRow::Agent(agent) => agent_lines(app, width, agent, (state, now), theme).into(),
        BenchRow::New => vec![new_bench_line(width, state, theme)],
    }
}

/// `●  fix the parser ▾   #3`, then `gate vs opus-5-5 · A 3–1 B · 2 h
/// ago` muted under the name. A benchmark the user stopped is muted.
fn bench_lines<'a>(
    app: &App,
    width: usize,
    index: usize,
    (state, now): (CellState, &DateTime<Local>),
    theme: &Theme,
) -> [Line<'a>; BENCH_ROWS] {
    let view = &app.bench().benches[index];
    let dot = detail::bench_dot(view);
    let icon = StatusIcon::new(dot.glyph(), dot.color(theme));
    let color = if dot == crate::components::StatusDot::Off {
        theme.colors.muted
    } else {
        theme.colors.list_primary
    };
    let cell = cell_style(theme, state, Style::default().fg(color));
    let fold = if !app.bench_has_agents(index) {
        None
    } else if app.bench_unfolded(index) {
        Some(" ▾")
    } else {
        Some(" ▸")
    };
    let work = label::work(view);
    let name = if work.is_empty() {
        label::number(view).to_string()
    } else {
        work
    };
    let end = AgentRowEnd::definition(width, (Some(label::number(view)), CODE_WIDTH));
    let first = tree_row(
        width,
        ("", theme.colors.muted),
        icon,
        (
            &name,
            fold.map(|fold| RowBadge::new(fold, theme.colors.muted)),
        ),
        cell,
        (&end, None),
        &[],
    );
    let muted = cell_style(theme, state, Style::default().fg(theme.colors.muted));
    let second = detail_row(
        width,
        "",
        &detail::bench_detail(view, now),
        (muted.bg, muted.text),
        theme,
    );
    [first, second]
}

/// An agent of an unfolded benchmark, on the tree hanging from the
/// benchmark's name, the spinner on it while it works: an arm's, muted,
/// with its letter at the right; a run, with its name there; or, muted,
/// an agent a run spawned. Under it, its detail, the guides running on.
fn agent_lines<'a>(
    app: &App,
    width: usize,
    at: BenchAgent,
    (state, now): (CellState, &DateTime<Local>),
    theme: &Theme,
) -> [Line<'a>; BENCH_ROWS] {
    let view = &app.bench().benches[at.bench];
    let list = app.bench_agent_list(at.archived);
    let agent = &list[at.index];
    let guides = spawn_guides_below(list, at.index, at.top);
    let icon = if app.agent_thinking(agent) {
        working_icon(app, theme)
    } else {
        StatusIcon::new("", theme.colors.muted)
    };
    let color = if at.arm || agent.depth > at.top + 2 {
        theme.colors.muted
    } else {
        theme.colors.list_primary
    };
    let cell = cell_style(theme, state, Style::default().fg(color));
    let code = detail::agent_code(view, agent, at.arm);
    let end = AgentRowEnd::definition(width, (code, CODE_WIDTH));
    let first = tree_row(
        width,
        (&guides, theme.colors.faint),
        icon,
        (&agent.name, None),
        cell,
        (&end, None),
        &[],
    );
    let muted = cell_style(theme, state, Style::default().fg(theme.colors.muted));
    let second = detail_row(
        width,
        &status_guides(&guides),
        &detail::agent_detail(view, agent, at.arm, now),
        (muted.bg, muted.text),
        theme,
    );
    [first, second]
}
