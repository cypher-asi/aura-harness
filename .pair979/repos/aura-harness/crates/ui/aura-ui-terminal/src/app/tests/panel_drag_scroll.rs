//! A selection dragged past the top or bottom of a panel's rows scrolls
//! them, in every list of the side and Record panels whose rows overflow,
//! and keeps scrolling while the pointer stays there: the rows scrolled
//! in are selected, no highlight moves, and letting go stops it.

use super::right_panels::{pointer, right_panels, screen, select_cells};
use super::*;
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::layout::Position;
use ratatui::style::Modifier;

/// Let the view scroll under the selection, a step and a frame at a
/// time, as ticks do, `steps` times while it does.
fn scroll_under(app: &mut App, steps: usize) {
    for _ in 0..steps {
        if !app.selection_scrolling() {
            return;
        }
        app.scroll_selection();
        screen(app);
    }
}

/// The first row of content `pane`'s rows at `at` show.
fn top(app: &App, pane: Pane, at: Position) -> Option<usize> {
    app.scroll_view_at(pane, at).map(|(_, top)| top)
}

/// The lower half of `area`, where a press leaves rows above it to
/// select as they scroll back in.
const fn middle(area: Rect) -> Rect {
    let half = area.height / 2;
    Rect {
        y: area.y + half,
        height: area.height - half,
        ..area
    }
}

/// Whether the cell at `at` is drawn selected.
fn selected_at(app: &mut App, at: Position) -> bool {
    screen(app)[(at.x, at.y)]
        .modifier
        .contains(Modifier::REVERSED)
}

/// Wheel the rows of the panel in `area` back to their first.
fn to_the_top(app: &mut App, area: Rect) {
    let center = (area.x + area.width / 2, area.y + area.height / 2);
    for _ in 0..super::wheel_every_list::ROWS {
        pointer(app, MouseEventKind::ScrollUp, center);
    }
    screen(app);
}

/// Whether the wheel scrolls the rows of `pane` at `at`, in an app drawn
/// as the one tested: they overflow.
fn overflows(app: &mut App, pane: Pane, at: (u16, u16)) -> bool {
    let first = Position::new(at.0, at.1);
    let before = top(app, pane, first);
    for _ in 0..3 {
        pointer(app, MouseEventKind::ScrollDown, at);
        screen(app);
    }
    top(app, pane, first) != before
}

/// Hold the drag at `at` for `steps` ticks; whether it scrolled the
/// rows under it.
fn hold(app: &mut App, at: (u16, u16), steps: usize) -> bool {
    pointer(app, MouseEventKind::Drag(MouseButton::Left), at);
    let scrolling = app.selection_scrolling();
    scroll_under(app, steps);
    scrolling
}

/// Drag a selection from a row in the middle of `app`'s panel below its
/// rows and back above them, checking each way; what went wrong.
fn drag_past_both_edges(app: &mut App, list: &super::wheel_every_list::List) -> Vec<String> {
    let name = &list.name;
    let area = (list.area)(app).expect("drawn");
    let Some((pane, from, _)) = select_cells(app, middle(area)) else {
        return vec![format!("{name}: no text to select")];
    };
    let Some((rows, start)) = app.scroll_view_at(pane, Position::new(from.0, from.1)) else {
        return vec![format!("{name}: no rows that scroll")];
    };
    let first = Position::new(from.0, rows.y);
    let last = Position::new(from.0, rows.bottom() - 1);
    let highlight = (list.highlight)(app);
    let mut failed = Vec::new();
    let mut check = |held: bool, what: &str| {
        if !held {
            failed.push(format!("{name}: {what}"));
        }
    };
    pointer(app, MouseEventKind::Down(MouseButton::Left), from);
    screen(app);

    let below = (from.0, rows.bottom().min(29));
    check(
        hold(app, below, 3),
        "held below its rows, it does not scroll",
    );
    let down = top(app, pane, first).unwrap_or(start);
    check(down > start, "the rows did not scroll down");
    check(
        selected_at(app, last),
        "the rows scrolled in from below are not selected",
    );

    let above = (from.0, rows.y - 1);
    check(
        hold(app, above, 2),
        "held above its rows, it does not scroll",
    );
    let up = top(app, pane, first).unwrap_or(down);
    check(up < down, "the rows did not scroll back up");
    check(
        selected_at(app, first),
        "the rows scrolled in from above are not selected",
    );
    check((list.highlight)(app) == highlight, "the highlight moved");

    pointer(app, MouseEventKind::Up(MouseButton::Left), above);
    check(
        !app.selection_scrolling(),
        "it still scrolls after the release",
    );
    failed
}

#[test]
fn a_selection_held_past_any_overflowing_panels_rows_scrolls_them() {
    let mut failed = Vec::new();
    let mut tested = Vec::new();
    for ((mut app, list), (mut wheeled, _)) in right_panels().into_iter().zip(right_panels()) {
        screen(&mut app);
        screen(&mut wheeled);
        let area = (list.area)(&app).expect("drawn");
        // A list drawn at its end, around its highlight, scrolls up first.
        to_the_top(&mut app, area);
        to_the_top(&mut wheeled, area);
        let Some((pane, from, _)) = select_cells(&app, middle(area)) else {
            continue;
        };
        if !overflows(&mut wheeled, pane, from) {
            continue;
        }
        failed.extend(drag_past_both_edges(&mut app, &list));
        tested.push(list.name);
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    for name in [
        "ChannelQueue (channel open: true)",
        "ChannelHistory (channel open: true)",
        "Files (channel open: false)",
        "Kernel",
        "Trace (channel open: false)",
    ] {
        assert!(tested.iter().any(|t| t == name), "{name} in {tested:?}");
    }
}
