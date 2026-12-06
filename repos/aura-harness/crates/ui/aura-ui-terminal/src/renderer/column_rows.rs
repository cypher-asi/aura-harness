//! The Chat column's rows: the chat, the plan bar, the to-do drawer, the
//! benchmarks, the queue, the input and the footer, and the reply card
//! while the user writes a reply (`reply_card`). The card sits right
//! above the input, or above the to-do drawer while the drawer has rows,
//! so a reply's card is the first thing over the list the user sees.
//!
//! The chat keeps a floor, [`MIN_CHAT_ROWS`] rows of text under its full
//! header bar and between its body's borders, so it can still be read
//! and scrolled on a short screen or in a small window. The panels docked
//! under it give up rows before it does, and they shrink rather than fold
//! or push the chat into a scroll of its own: each already shows fewer
//! rows behind `+N more` in less room, then its header alone, then
//! nothing. They go short in a fixed order, the to-do drawer first, then
//! the input's extra rows, the reply card (whole or not at all), the
//! plan bar, the benchmark panel and the queue last, so the input grows
//! as it would with the drawer closed.
//!
//! A maximized to-do drawer is the exception: the user asked it to cover
//! the chat, so the chat keeps only its least, [`CHAT_LEAST`] rows.
//! Screens too short even for the floor give the chat what is left.

use super::{
    bench_panel, header, hud, input, plan_bar, queue_panel, reply_card, review_bar, todo_drawer,
};
use crate::App;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use std::cell::Cell;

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
/// benchmarks, queue, input and footer rows, and the reply card's.
pub(super) fn chat_column_rows(content: Rect, column: Rect, app: &App) -> ([Rect; 7], Rect) {
    if app.page_in_chat_column() {
        let rows = shell_column_rows(column);
        return (
            rows,
            Rect {
                height: 0,
                ..rows[6]
            },
        );
    }
    // The chat keeps its floor and the input its first row; the rest is
    // handed out in the order the module's doc gives, last to go short
    // first.
    let left = Cell::new(
        content
            .height
            .saturating_sub(hud::FOOTER_ROWS + input::BOX_ROWS + 1 + chat_floor(app)),
    );
    let take = |wanted: u16| {
        let rows = wanted.min(left.get());
        left.set(left.get() - rows);
        rows
    };
    let queue_rows = take(queue_panel::height(app));
    let bench_rows = take(bench_panel::height(app));
    // The plans waiting for review share the plan bar's rows, above it.
    let plan_rows = take(plan_bar::height(app, column.width) + review_bar::height(app));
    // The card shows whole or not at all.
    let card = reply_card::height(app, column.width);
    let card_rows = if card <= left.get() { take(card) } else { 0 };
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
    let heights = Heights {
        plan: plan_rows,
        card: card_rows,
        drawer: drawer_rows,
        bench: bench_rows,
        queue: queue_rows,
        input: input_rows,
    };
    split_column(column, &heights)
}

/// Rows each part under the chat takes.
struct Heights {
    plan: u16,
    card: u16,
    drawer: u16,
    bench: u16,
    queue: u16,
    input: u16,
}

/// The Chat `column` cut into the chat, plan bar, to-do drawer,
/// benchmarks, queue, input and footer rows of `heights`, and the reply
/// card's: over the drawer while it has rows, else over the input.
fn split_column(column: Rect, heights: &Heights) -> ([Rect; 7], Rect) {
    let over_drawer = heights.drawer > 0;
    let (card_over_drawer, card_over_input) = if over_drawer {
        (heights.card, 0)
    } else {
        (0, heights.card)
    };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(CHAT_LEAST),
            Constraint::Length(heights.plan),
            Constraint::Length(card_over_drawer),
            Constraint::Length(heights.drawer),
            Constraint::Length(heights.bench),
            Constraint::Length(heights.queue),
            Constraint::Length(card_over_input),
            Constraint::Length(heights.input),
            Constraint::Length(hud::FOOTER_ROWS),
        ])
        .split(column);
    let card = if over_drawer { rows[2] } else { rows[6] };
    (
        [
            rows[0], rows[1], rows[3], rows[4], rows[5], rows[7], rows[8],
        ],
        card,
    )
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
