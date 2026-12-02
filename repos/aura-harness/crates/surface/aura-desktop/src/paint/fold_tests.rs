use super::*;
use crate::chrome::Chrome;
use crate::grid::{Metrics, Palette};
use crate::paint::{Painter, View};
use crate::scene::Fill;
use crate::tab_bar::Bar;
use crate::text::TextSystem;
use aura_ui_terminal::ListBand;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color as TermColor, Style};

const COLS: u16 = 20;
const ROWS: u16 = 4;
const GRAY: (u8, u8, u8) = (90, 90, 90);
const GREEN: (u8, u8, u8) = (0, 160, 0);
const BLUE: (u8, u8, u8) = (0, 0, 200);
const RED: (u8, u8, u8) = (200, 0, 0);

fn with_view<R>(
    buffer: &Buffer,
    bands: &[ListBand],
    fold: Option<Fold<'_>>,
    then: impl FnOnce(&View<'_>) -> R,
) -> R {
    let palette = Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber"));
    let (bar, chrome) = (Bar::default(), Chrome::default());
    let view = View {
        size: crate::geom::Size::new(168.0, 29.0 + 9.0 + 72.0 + 9.0),
        cells: &buffer.content,
        cols: COLS,
        rows: ROWS,
        prose: &[],
        content: &[],
        panes: &[],
        bands,
        lists: &[],
        cursor: None,
        metrics: Metrics::new(14.0),
        palette,
        bar: &bar,
        chrome: &chrome,
        slide: None,
        slides: &[],
        canvas: None,
        workflow: None,
        context: None,
        fold,
        chat: None,
    };
    then(&view)
}

fn paint(buffer: &Buffer, fold: Option<Fold<'_>>) -> Vec<Quad> {
    with_view(buffer, &[], fold, |view| {
        let mut text = TextSystem::new();
        Painter::default().paint_with(view, &mut text).quads.clone()
    })
}

/// The quads `buffer` paints on `row`, kept for a row that is going.
fn going(buffer: &Buffer, row: u16) -> Vec<(u16, Quad)> {
    with_view(buffer, &[], None, |view| {
        let mut text = TextSystem::new();
        let quads = Painter::default().paint_with(view, &mut text).quads.clone();
        rows_of(&quads, view, &(0..usize::from(COLS)), 0..ROWS, |y| y == row)
    })
}

fn fills(quads: &[Quad], (r, g, b): (u8, u8, u8)) -> Vec<(i32, u32)> {
    quads
        .iter()
        .filter(|quad| quad.fill == Fill::Solid && quad.color[..3] == [r, g, b])
        .map(|quad| (quad.y, quad.h))
        .collect()
}

/// Rows of text on their own backgrounds.
fn lines(rows: &[(u16, &str, (u8, u8, u8))]) -> Buffer {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    for &(y, text, (r, g, b)) in rows {
        buffer.set_string(0, y, text, Style::default().bg(TermColor::Rgb(r, g, b)));
    }
    buffer
}

fn fold_of<'a>(was: &'a [Option<u16>], gone: &'a [(u16, Quad)], at: f32) -> Fold<'a> {
    Fold {
        columns: 0..usize::from(COLS),
        rows: 0..ROWS,
        was,
        gone,
        at,
    }
}

/// Where the green line, the blue child under it and the red row under
/// that are painted, a list open on row 0.
fn open_rows() -> (Buffer, [(i32, u32); 3]) {
    let open = lines(&[(0, "line", GREEN), (1, "child", BLUE), (2, "next", RED)]);
    let settled = paint(&open, None);
    let placed = [
        fills(&settled, GREEN)[0],
        fills(&settled, BLUE)[0],
        fills(&settled, RED)[0],
    ];
    (open, placed)
}

#[test]
fn a_row_opening_under_its_line_grows_and_pushes_the_rows_under_it_down() {
    let (open, [line, child, next]) = open_rows();
    assert_eq!(next.0 - child.0, 18, "a grid row apart");
    let was = [Some(0), None, Some(1), Some(2)];
    let at = |at: f32| paint(&open, Some(fold_of(&was, &[], at)));

    let shut = at(0.0);
    assert_eq!(fills(&shut, GREEN), [line], "the line stays");
    assert!(fills(&shut, BLUE).is_empty(), "the new row is still shut");
    assert_eq!(
        fills(&shut, RED),
        [(child.0, 18)],
        "the next row is up where it was"
    );

    let half = at(0.5);
    assert_eq!(fills(&half, BLUE), [(child.0, 9)], "half the new row");
    assert_eq!(
        fills(&half, RED),
        [(child.0 + 9, 18)],
        "the next row has come down that far"
    );

    let done = at(1.0);
    assert_eq!(fills(&done, BLUE), [child]);
    assert_eq!(fills(&done, RED), [next]);
}

#[test]
fn a_row_closing_under_its_line_shrinks_and_pulls_the_rows_under_it_up() {
    let (open, [line, child, next]) = open_rows();
    let closed = lines(&[(0, "line", GREEN), (1, "next", RED)]);
    let gone = going(&open, 1);
    assert!(!gone.is_empty(), "the row going was painted");
    let was = [Some(0), Some(2), Some(3), None];
    let at = |at: f32| paint(&closed, Some(fold_of(&was, &gone, at)));

    let still = at(0.0);
    assert_eq!(fills(&still, GREEN), [line]);
    assert_eq!(
        fills(&still, BLUE),
        [child],
        "the row going still fills its place"
    );
    assert_eq!(
        fills(&still, RED),
        [next],
        "and the next row is still under it"
    );

    let half = at(0.5);
    assert_eq!(fills(&half, BLUE), [(child.0, 9)]);
    assert_eq!(fills(&half, RED), [(child.0 + 9, 18)]);

    let shut = at(1.0);
    assert!(fills(&shut, BLUE).is_empty());
    assert_eq!(fills(&shut, RED), [(child.0, 18)]);
}

#[test]
fn a_line_that_moves_up_takes_the_rows_over_it_along_and_opens_under_itself() {
    let (open, [line, child, next]) = open_rows();
    let before = lines(&[(0, "top", GRAY), (1, "line", GREEN), (2, "next", RED)]);
    let gone = going(&before, 0);
    let was = [Some(1), None, Some(2), Some(3)];
    let at = |at: f32| paint(&open, Some(fold_of(&was, &gone, at)));

    let shut = at(0.0);
    assert_eq!(
        fills(&shut, GRAY),
        [line],
        "the row over the line is still there"
    );
    assert_eq!(
        fills(&shut, GREEN),
        [(child.0, line.1)],
        "the line is still where it was"
    );
    assert!(fills(&shut, BLUE).is_empty(), "the new row is shut");
    assert_eq!(fills(&shut, RED), [next], "what is under the list stays");

    let half = at(0.5);
    assert_eq!(
        fills(&half, GRAY),
        [(line.0, 9)],
        "the row over the line is half pushed out of the top"
    );
    assert_eq!(fills(&half, GREEN), [(line.0 + 9, line.1)]);
    assert_eq!(fills(&half, BLUE), [(child.0 + 9, 9)]);
    assert_eq!(fills(&half, RED), [next]);
}

#[test]
fn a_line_that_moves_down_brings_the_rows_over_it_back_and_closes_under_itself() {
    let (open, [line, child, next]) = open_rows();
    let closed = lines(&[(0, "top", GRAY), (1, "line", GREEN), (2, "next", RED)]);
    let gone = going(&open, 1);
    let was = [None, Some(0), Some(2), Some(3)];
    let at = |at: f32| paint(&closed, Some(fold_of(&was, &gone, at)));

    let still = at(0.0);
    assert!(
        fills(&still, GRAY).is_empty(),
        "the row over the line is still out of the top"
    );
    assert_eq!(
        fills(&still, GREEN),
        [line],
        "the line is still up where it was"
    );
    assert_eq!(fills(&still, BLUE), [child]);
    assert_eq!(fills(&still, RED), [next]);

    let half = at(0.5);
    assert_eq!(
        fills(&half, GRAY),
        [(line.0, 9)],
        "it comes in from the top"
    );
    assert_eq!(fills(&half, GREEN), [(line.0 + 9, line.1)]);
    assert_eq!(fills(&half, BLUE), [(child.0 + 9, 9)]);
    assert_eq!(fills(&half, RED), [next]);

    let shut = at(1.0);
    assert_eq!(fills(&shut, GREEN), [(child.0, line.1)]);
    assert!(fills(&shut, BLUE).is_empty());
}

#[test]
fn rows_in_a_stretched_list_move_as_tall_as_they_are_painted() {
    let buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    let band = ListBand::new(0..COLS, 1..4, (2, 27));
    with_view(&buffer, &[band], None, |view| {
        let lines = Lines::new(view, &(0..usize::from(COLS)), 0..ROWS).expect("rows move");
        let first = lines.tops[0];
        let tops: Vec<i32> = lines.tops.iter().map(|top| top - first).collect();
        assert_eq!(
            tops,
            [0, 18, 45, 72, 72],
            "the band's two drawn rows are 27 pixels tall, the row it leaves blank none"
        );
        let (left, top) = (lines.left as f32, first as f32);
        let quad = |y: f32, h: f32| {
            Quad::solid(left + 2.0, top + y, left + 10.0, top + y + h, [1; 4]).expect("a quad")
        };
        assert_eq!(
            lines.row_of(quad(47.0, 20.0)),
            Some(2),
            "the band's second line"
        );
        assert_eq!(lines.row_of(quad(20.0, 20.0)), Some(1));
        assert_eq!(
            lines.row_of(quad(0.0, 300.0)),
            None,
            "what runs the length of the panel stays"
        );
    });
}

#[test]
fn a_blank_row_a_stretched_list_leaves_is_not_one_it_drew() {
    let buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    let band = ListBand::new(0..COLS, 1..4, (2, 27));
    with_view(&buffer, &[band], None, |view| {
        let lines = Lines::new(view, &(0..usize::from(COLS)), 0..ROWS).expect("rows move");
        let was = [Some(0), None, Some(1), Some(2)];
        assert_eq!(
            pairs(&fold_of(&was, &[], 0.0), &lines),
            [(0, 0), (1, 2)],
            "the last row was drawn, and is now left blank with no height"
        );
    });
}
