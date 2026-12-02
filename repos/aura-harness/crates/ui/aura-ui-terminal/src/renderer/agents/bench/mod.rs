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
//! The whole two-row item is one row of the list: the wheel, the pointer
//! and the highlight move by item (`BENCH_ROWS`). What an item shows, a
//! benchmark's numbers, an agent's chat or the form, is in the chat
//! panel, and the item of what it shows is lit.

mod detail;
mod label;
#[cfg(test)]
mod tests;

use super::projects::{spawn_guides_below, status_guides};
use super::{split_pinned_items, working_icon};
use crate::app::{AgentsTab, BenchAgent, BenchRow, HoverTarget, BENCH_ROWS};
use crate::components::{cell_style, CellState, RowBadge, StatusIcon};
use crate::renderer::chrome::{Body, ScrollView};
use crate::view::{ItemBadge, ListItem, ListRow, ListView, RowEnd, SecondRow};
use crate::{App, Icon, PaneTab, Theme};
use chrono::{DateTime, Local};
use ratatui::{layout::Rect, style::Style, Frame};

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
    let (rows_area, bottom_row) = split_pinned_items(app, area, body, BENCH_ROWS);
    let visible = usize::from(rows_area.height);
    app.set_bench_rows_area(rows_area);
    app.set_new_bench_area(bottom_row);
    // A panel too short for an item's two rows still shows its name.
    app.sync_bench_list_scroll((visible / BENCH_ROWS).max(1));

    let lit = app.shown_bench_row();
    let first = app.bench_list_scroll();
    let now = Local::now();
    let rows = app.bench_rows();
    let new_bench = rows.len() - 1;
    let mut used = 0;
    let mut shown = Vec::new();
    let items = rows.iter().enumerate().take(new_bench).skip(first);
    for (index, row) in items {
        if used >= visible {
            break;
        }
        let state = row_state(app, index, lit == Some(index));
        shown.push(ListRow::Item(bench_item(app, *row, (state, &now), theme)));
        used += BENCH_ROWS;
    }
    let text = if app.bench().loaded() {
        "No benchmarks yet."
    } else {
        "Loading…"
    };
    let new_state = row_state(app, new_bench, lit == Some(new_bench));
    let list = ListView {
        rows: shown,
        first,
        total: new_bench,
        empty: (new_bench == 0).then(|| text.to_owned()),
        pinned: Some(new_bench_item(app, new_state, theme)),
        ..ListView::default()
    };
    let scroll = ScrollView {
        total: new_bench * BENCH_ROWS,
        visible,
        first: first * BENCH_ROWS,
    };
    let body = Body::new(area, rows_area).with_pinned(bottom_row);
    let tab = PaneTab::Agents(AgentsTab::Bench);
    body.draw_rows(frame, app, (tab, list), scroll, theme);
}

/// Whether row `index` is lit, as what the chat panel shows, or under the
/// pointer.
fn row_state(app: &App, index: usize, selected: bool) -> CellState {
    let hovered = app.hover() == Some(HoverTarget::BenchRow(index));
    CellState::of(selected, hovered)
}

/// `+  New bench`, the one item on a single row.
fn new_bench_item(app: &App, state: CellState, theme: &Theme) -> ListItem {
    let cell = cell_style(theme, state, Style::default().fg(theme.colors.muted));
    let icon = StatusIcon::new(
        app.icon(Icon::Add),
        cell.text.fg.unwrap_or(theme.colors.muted),
    );
    ListItem::new(state, icon, "New bench")
}

/// An item of the list.
fn bench_item(
    app: &App,
    row: BenchRow,
    (state, now): (CellState, &DateTime<Local>),
    theme: &Theme,
) -> ListItem {
    match row {
        BenchRow::Bench(index) => bench_item_at(app, index, (state, now), theme),
        BenchRow::Agent(agent) => agent_item(app, agent, (state, now), theme),
        BenchRow::New => new_bench_item(app, state, theme),
    }
}

/// `●  fix the parser ▾   #3`, then `gate vs opus-5-5 · A 3–1 B · 2 h
/// ago` muted under the name. A benchmark the user stopped is muted.
fn bench_item_at(
    app: &App,
    index: usize,
    (state, now): (CellState, &DateTime<Local>),
    theme: &Theme,
) -> ListItem {
    let view = &app.bench().benches[index];
    let dot = detail::bench_dot(view);
    let icon = StatusIcon::new(dot.glyph(), dot.color(theme));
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
    ListItem {
        guides: Some(String::new()),
        guides_color: Some(theme.colors.muted),
        badge: fold.map(|fold| ItemBadge::from_row(RowBadge::shape(fold, theme.colors.muted))),
        end: Some(RowEnd::Code {
            code: Some(label::number(view).to_owned()),
            column: CODE_WIDTH,
        }),
        second: Some(SecondRow {
            guides: String::new(),
            text: detail::bench_detail(view, now),
            color: theme.colors.muted,
        }),
        ..ListItem::new(state, icon, name)
    }
}

/// An agent of an unfolded benchmark, on the tree hanging from the
/// benchmark's name, the spinner on it while it works: an arm's, muted,
/// with its letter at the right; a run, with its name there; or, muted,
/// an agent a run spawned. Under it, its detail, the guides running on.
fn agent_item(
    app: &App,
    at: BenchAgent,
    (state, now): (CellState, &DateTime<Local>),
    theme: &Theme,
) -> ListItem {
    let view = &app.bench().benches[at.bench];
    let list = app.bench_agent_list(at.archived);
    let agent = &list[at.index];
    let guides = spawn_guides_below(list, at.index, at.top);
    let icon = if app.agent_thinking(agent) {
        working_icon(app, theme)
    } else {
        StatusIcon::new("", theme.colors.muted)
    };
    let code = detail::agent_code(view, agent, at.arm);
    ListItem {
        guides: Some(guides.clone()),
        end: Some(RowEnd::Code {
            code: code.map(str::to_owned),
            column: CODE_WIDTH,
        }),
        second: Some(SecondRow {
            guides: status_guides(&guides),
            text: detail::agent_detail(view, agent, at.arm, now),
            color: theme.colors.muted,
        }),
        ..ListItem::new(state, icon, agent.name.clone())
    }
}
