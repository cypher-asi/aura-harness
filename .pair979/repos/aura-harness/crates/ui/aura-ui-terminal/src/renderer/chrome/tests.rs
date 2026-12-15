//! A panel body draws its rows inside the side padding and a scrollbar
//! on its right border while they overflow.

use super::*;
use ratatui::{backend::TestBackend, Terminal};

#[test]
fn a_body_fills_its_rows_and_keeps_blank_columns_for_text() {
    let inner = Rect::new(1, 1, 20, 6);
    assert_eq!(pad_sides(inner), Rect::new(3, 1, 16, 6));
    let narrow = Rect::new(1, 1, 4, 6);
    assert_eq!(pad_sides(narrow), narrow, "no columns to spare");

    let body = Body::new(Rect::new(0, 0, 22, 8), inner);
    assert_eq!(body.rows(), inner, "rows meet the borders");
    assert_eq!(body.visible(), 6);
    assert_eq!(body.width(), 20);
    assert_eq!(body.text_width(), 16);
}

/// The rows of a 30x6 panel with a document `lines` long drawn from
/// line `first`.
fn document(lines: usize, first: usize) -> Vec<String> {
    let theme = Theme::cyber();
    let mut terminal = Terminal::new(TestBackend::new(30, 6)).expect("test terminal");
    terminal
        .draw(|frame| {
            let panel = frame.area();
            let inner = render_body_block(frame, panel, false, &theme).unwrap();
            let body = Body::new(panel, inner);
            let lines = (0..lines)
                .map(|n| Line::from(format!("line {n}")))
                .collect();
            body.draw_document(frame, lines, first, &theme);
        })
        .expect("draw");
    let buffer = terminal.backend().buffer();
    (0..6)
        .map(|y| (0..30).map(|x| buffer[(x, y)].symbol()).collect())
        .collect()
}

fn right_border(rows: &[String]) -> String {
    rows[1..5]
        .iter()
        .filter_map(|row| row.chars().last())
        .collect()
}

#[test]
fn a_document_sits_inside_the_side_padding_and_scrolls_when_longer_than_its_body() {
    let rows = document(10, 2);
    assert!(rows[1].starts_with("│  line 2"), "{rows:?}");
    assert!(rows[4].starts_with("│  line 5"), "no hint row: {rows:?}");
    assert!(right_border(&rows).contains('┃'), "{rows:?}");

    let rows = document(2, 0);
    assert_eq!(
        right_border(&rows),
        "││││",
        "a document that fits: {rows:?}"
    );
}
