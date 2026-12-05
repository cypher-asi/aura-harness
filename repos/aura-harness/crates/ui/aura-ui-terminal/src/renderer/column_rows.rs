//! The Chat column's rows: the chat, the plan bar, the to-do drawer, the
//! benchmarks, the queue, the input and the footer.
//!
//! The chat keeps a floor, [`MIN_CHAT_ROWS`] rows of text under its full
//! header bar and between its body's borders, so it can still be read
//! and scrolled on a short screen or in a small window. The panels docked
//! under it give up rows before it does, and they shrink rather than fold
//! or push the chat into a scroll of its own: each already shows fewer
//! rows behind `+N more` in less room, then its header alone, then
//! nothing. They go short in a fixed order, the to-do drawer first, then
//! the input's extra rows, the plan bar, the benchmark panel and the
//! queue last, so the input grows as it would with the drawer closed.
//!
//! A maximized to-do drawer is the exception: the user asked it to cover
//! the chat, so the chat keeps only its least, [`CHAT_LEAST`] rows.
//! Screens too short even for the floor give the chat what is left.

use super::{bench_panel, header, hud, input, plan_bar, queue_panel, review_bar, todo_drawer};
use crate::App;
use ratatui::layout::{Constraint, Direction, Layout, Rect};

/// Rows of text the chat keeps with panels docked under it. Scrolled to
/// its end, half of them are the runway, so its last lines still show.
pub const MIN_CHAT_ROWS: u16 = 4;

/// Rows the chat panel keeps under a maximized drawer, or on a screen
/// too short for [`chat_floor`].
const CHAT_LEAST: u16 = 3;

/// Rows of the chat body's top and bottom borders.
const BODY_BORDER_ROWS: u16 = 2;

/// Rows the chat panel keeps before the panels under it take any: its
/// whole header bar, its body's borders and [`MIN_CHAT_ROWS`] of text,
/// or [`CHAT_LEAST`] under a maximized drawer.
fn chat_floor(app: &App) -> u16 {
    if app.todo_drawer_shown() && app.todo_drawer_maximized() {
        return CHAT_LEAST;
    }
    header::full_height(app.host_chrome()) + BODY_BORDER_ROWS + MIN_CHAT_ROWS
}

/// Split the Chat `column` into the chat, plan bar, to-do drawer,
/// benchmarks, queue, input and footer rows.
pub(super) fn chat_column_rows(content: Rect, column: Rect, app: &App) -> [Rect; 7] {
    if !app.shell_app().is_home() {
        return shell_column_rows(column);
    }
    // The chat keeps its floor and the input its first row; the rest is
    // handed out in the order the module's doc gives, last to go short
    // first.
    let mut left = content
        .height
        .saturating_sub(hud::FOOTER_ROWS + input::BOX_ROWS + 1 + chat_floor(app));
    let mut take = |wanted: u16| {
        let rows = wanted.min(left);
        left -= rows;
        rows
    };
    let queue_rows = take(queue_panel::height(app));
    let bench_rows = take(bench_panel::height(app));
    // The plans waiting for review share the plan bar's rows, above it.
    let plan_rows = take(plan_bar::height(app, column.width) + review_bar::height(app));
    // The terminal's prompt follows its output inside the chat, and SWARM
    // keeps the box away as the terminal does, so neither takes rows of
    // its own under it.
    let input_rows = if app.input_minimized() {
        0
    } else {
        // The input's first row was kept for it above; `take` holds the
        // rest to what is left.
        let typed = input::input_rows(column, app, u16::MAX);
        take(typed - 1) + 1 + input::BOX_ROWS
    };
    let drawer_rows = take(todo_drawer::height(app, column.width));
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(CHAT_LEAST),
            Constraint::Length(plan_rows),
            Constraint::Length(drawer_rows),
            Constraint::Length(bench_rows),
            Constraint::Length(queue_rows),
            Constraint::Length(input_rows),
            Constraint::Length(hud::FOOTER_ROWS),
        ])
        .split(column);
    [
        rows[0], rows[1], rows[2], rows[3], rows[4], rows[5], rows[6],
    ]
}

/// The Chat column of Profile or Settings: one main panel down to the
/// footer, every row between them empty.
fn shell_column_rows(column: Rect) -> [Rect; 7] {
    let footer_rows = hud::FOOTER_ROWS.min(column.height);
    let main = Rect {
        height: column.height - footer_rows,
        ..column
    };
    let none = Rect {
        y: main.bottom(),
        height: 0,
        ..column
    };
    let footer = Rect {
        height: footer_rows,
        ..none
    };
    [main, none, none, none, none, none, footer]
}
