//! The notice under the right column follows the border choice of the
//! panel it opens in: with that border off, no line is drawn above it or
//! around it, and its words stay where they are with the border on.

use super::*;
use crate::{BorderPanel, PanelBorders};

/// What line drawing can leave in a cell.
const LINES: &str = "│─┌┐└┘├┤┬┴┼╭╮╰╯";

/// An app whose FILES tab never says it is loading: its wait for the tree
/// runs on the real clock, so a frame drawn late on a loaded machine would
/// show "Loading files…" where the frame before it showed nothing.
fn held_app() -> crate::App {
    let mut app = app_with_model(None);
    app.hold_loading_waits();
    app
}

fn rows_drawn_with(app: &mut crate::App, theme: &Theme) -> Vec<Vec<String>> {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 30)).unwrap();
    terminal
        .draw(|frame| super::super::render(frame, app, theme))
        .unwrap();
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol().to_string())
                .collect()
        })
        .collect()
}

/// The notice's band with the borders on: the raised border's row down
/// to the box's bottom row, and the columns from the box's left edge to
/// its right one.
fn band(rows: &[Vec<String>]) -> (std::ops::Range<usize>, std::ops::RangeInclusive<usize>) {
    let words = rows
        .iter()
        .position(|row| row.concat().contains("Copied 4 characters"))
        .expect("the notice on screen");
    let row = &rows[words];
    let at = row.concat();
    let tick = row.iter().position(|cell| cell == "✓").expect("its glyph");
    let left = (0..tick).rev().find(|&x| row[x] == "│").expect("its side");
    let right = (tick..row.len())
        .find(|&x| row[x] == "│")
        .expect("its far side");
    assert!(
        rows[words - 1][left] == "┌" && rows[words - 2][left] == "└",
        "the box under the raised border:\n{at}"
    );
    (words - 2..words + 2, left..=right)
}

#[test]
fn a_notice_in_a_panel_without_its_border_draws_no_lines() {
    let mut app = held_app();
    app.notify_copied(4, &Ok(()));
    app.notifications.settle();
    let lined = rows_drawn_with(&mut app, &Theme::cyber());
    let (rows, columns) = band(&lined);

    let right_off = PanelBorders::all(true)
        .with(BorderPanel::Kernel, false)
        .with(BorderPanel::Side, false);
    let bare = rows_drawn_with(&mut app, &Theme::cyber().with_borders(right_off));
    for y in rows.clone() {
        for x in columns.clone() {
            assert!(
                !LINES.contains(bare[y][x].as_str()),
                "a line at ({x}, {y}):\n{}",
                bare[y].concat()
            );
            if !LINES.contains(lined[y][x].as_str()) {
                assert_eq!(bare[y][x], lined[y][x], "the words stay at ({x}, {y})");
            }
        }
    }
}

#[test]
fn a_notice_keeps_its_lines_when_only_other_panels_lose_theirs() {
    let mut app = held_app();
    app.notify_copied(4, &Ok(()));
    app.notifications.settle();
    let lined = rows_drawn_with(&mut app, &Theme::cyber());
    let (rows, columns) = band(&lined);

    let others_off = PanelBorders::all(false)
        .with(BorderPanel::Kernel, true)
        .with(BorderPanel::Side, true);
    let kept = rows_drawn_with(&mut app, &Theme::cyber().with_borders(others_off));
    for y in rows {
        let span = |rows: &[Vec<String>]| rows[y][columns.clone()].concat();
        assert_eq!(span(&kept), span(&lined), "row {y}");
    }
}
