//! The pointer on a row of the to-do drawer lights it and moves none of
//! its text: every cell holds the same symbol and the same content-face
//! runs are recorded, pointer on the row or off it.

use super::todo_drawer_merges::drawer_app;
use super::*;
use crate::ContentRun;
use crossterm::event::MouseEventKind;
use ratatui::buffer::Buffer;

const WIDTH: u16 = 160;
const HEIGHT: u16 = 40;

/// What the screen shows of its text: each row's symbols, and the
/// content-face runs the front end sets in its own face.
#[derive(Debug, PartialEq, Eq)]
struct Text {
    rows: Vec<String>,
    runs: Vec<ContentRun>,
}

/// The screen drawn, its text and its cells.
fn draw(app: &mut crate::App) -> (Text, Buffer) {
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(WIDTH, HEIGHT)).unwrap();
    terminal
        .draw(|frame| super::super::render(frame, app, &test_theme()))
        .unwrap();
    let buffer = terminal.backend().buffer().clone();
    let rows = (0..HEIGHT)
        .map(|y| (0..WIDTH).map(|x| buffer[(x, y)].symbol()).collect())
        .collect();
    let runs = app.content_runs().to_vec();
    (Text { rows, runs }, buffer)
}

/// The rows of the drawer under its header, to the line under its last.
fn drawer_rows(rows: &[String]) -> std::ops::Range<u16> {
    let header = rows
        .iter()
        .position(|row| row.contains("TO-DO"))
        .expect("the drawer's header");
    let end = (header + 1..rows.len())
        .find(|&y| rows[y].contains('├') || rows[y].contains('└'))
        .expect("the drawer's bottom border");
    u16::try_from(header).unwrap()..u16::try_from(end).unwrap()
}

/// Move the pointer to each of `columns` on each row of the drawer, from
/// the chat above it, and assert the text stays put while something
/// lights.
fn assert_steady(app: &mut crate::App, columns: &[u16]) {
    let (first, _) = draw(app);
    let rows = drawer_rows(&first.rows);
    let mut lit_any = false;
    for y in rows {
        for &x in columns {
            mouse_at(app, MouseEventKind::Moved, (WIDTH / 2, 3));
            let (off, off_cells) = draw(app);
            mouse_at(app, MouseEventKind::Moved, (x, y));
            let (on, on_cells) = draw(app);
            lit_any |= off_cells != on_cells;
            assert_eq!(off.rows, on.rows, "the pointer at ({x}, {y}) moved text");
            assert_eq!(off.runs, on.runs, "the pointer at ({x}, {y}) moved a run");
        }
    }
    assert!(lit_any, "the pointer lit nothing");
}

#[test]
fn test_hovering_any_row_of_the_drawer_moves_none_of_its_text() {
    let mut app = drawer_app();
    assert_steady(&mut app, &[4, 7, 12, 40, WIDTH / 2]);
}

#[test]
fn test_hovering_the_opened_history_moves_none_of_its_text() {
    let mut app = drawer_app();
    assert!(app.toggle_todo_history());
    app.toggle_todo_maximized();
    assert_steady(&mut app, &[4, 7, 12, 40]);
}
