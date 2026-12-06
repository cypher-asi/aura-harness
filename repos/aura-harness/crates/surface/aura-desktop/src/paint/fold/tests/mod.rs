use super::*;
use crate::chrome::Chrome;
use crate::grid::{Metrics, Palette};
use crate::paint::{Painter, View};
use crate::scene::Fill;
use crate::tab_bar::Bar;
use crate::text::TextSystem;
use aura_ui_terminal::ListBand;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color as TermColor, Style};

const COLS: u16 = 20;
const ROWS: u16 = 4;
const GRAY: (u8, u8, u8) = (90, 90, 90);
const GREEN: (u8, u8, u8) = (0, 160, 0);
const BLUE: (u8, u8, u8) = (0, 0, 200);
const RED: (u8, u8, u8) = (200, 0, 0);

mod both_sides;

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
        was_tops: &[],
        notice: None,
        opens: true,
        at,
        motion: zui::motion::Transition::new(
            0.0,
            1.0,
            std::time::Instant::now(),
            aura_ui::design::FOLD_MOTION,
        ),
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
fn nothing_moving_is_painted_over_a_notice_under_the_rows() {
    let (open, [_, child, next]) = open_rows();
    let closed = lines(&[(0, "line", GREEN), (1, "next", RED)]);
    let gone = going(&open, 1);
    let was = [Some(0), Some(2), Some(3), None];
    // The notice starts on row 2, where the next row was before the click.
    let floor = next.0;
    let at = |at: f32, notice: Option<u16>| {
        let fold = Fold {
            notice,
            ..fold_of(&was, &gone, at)
        };
        paint(&closed, Some(fold))
    };
    assert_eq!(fills(&at(0.0, None), RED), [next], "without it, row 2");
    for step in [0.0, 0.5, 1.0] {
        let quads = at(step, Some(2));
        for (y, h) in fills(&quads, RED).into_iter().chain(fills(&quads, BLUE)) {
            assert!(
                y + h.cast_signed() <= floor,
                "{step}: {y}+{h} reaches the notice"
            );
        }
    }
    assert_eq!(
        fills(&at(0.0, Some(2)), BLUE),
        [child],
        "the row going stays"
    );
    assert_eq!(
        fills(&at(0.5, Some(2)), RED),
        [(child.0 + 9, 9)],
        "cut at it"
    );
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
        let (left, top) = (lines.columns.left as f32, first as f32);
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
            pairs(&fold_of(&was, &[], 0.0), &lines, &Before::new(&[], &lines)),
            [(0, 0), (1, 2)],
            "the last row was drawn, and is now left blank with no height"
        );
    });
}

#[test]
#[allow(clippy::cast_precision_loss)]
fn rows_that_change_height_with_the_fold_start_where_they_were_painted() {
    let (open, [line, child, next]) = open_rows();
    // Before the click the rows were painted 4 pixels lower and 20 pixels
    // tall, as a band holding fewer rows stretches them.
    let was_tops: Vec<i32> = (0..=4).map(|k| line.0 + 4 + 20 * k).collect();
    let was = [Some(0), None, Some(1), Some(2)];
    let at = |at: f32| {
        let fold = Fold {
            was_tops: &was_tops,
            ..fold_of(&was, &[], at)
        };
        paint(&open, Some(fold))
    };
    // A row moves by its middle, from where it was to where it is.
    let middle = |top: i32, h: u32| top as f32 + h as f32 / 2.0;
    let old_middle = |k: usize| (was_tops[k] + was_tops[k + 1]) as f32 / 2.0;
    let placed = |(top, h): (i32, u32), k: usize, ahead: f32| {
        let shift = ((old_middle(k) - middle(top, h)) * ahead).round() as i32;
        (top + shift, h)
    };

    let landed = at(0.0);
    assert_eq!(fills(&landed, GREEN), [placed(line, 0, 1.0)]);
    let green = fills(&landed, GREEN)[0];
    assert!(
        (middle(green.0, green.1) - old_middle(0)).abs() <= 0.5,
        "the line is centred where it was painted"
    );
    assert_eq!(
        fills(&landed, RED),
        [placed(next, 1, 1.0)],
        "the next row where it was painted, not where this frame's rows would put it"
    );
    assert!(fills(&landed, BLUE).is_empty(), "the new row is still shut");

    let half = at(0.5);
    assert_eq!(fills(&half, GREEN), [placed(line, 0, 0.5)]);
    assert_eq!(fills(&half, RED), [placed(next, 1, 0.5)]);

    let done = at(1.0);
    assert_eq!(fills(&done, GREEN), [line]);
    assert_eq!(fills(&done, BLUE), [child]);
    assert_eq!(fills(&done, RED), [next]);
}

#[test]
fn a_row_going_is_cut_from_where_it_was_painted() {
    let (open, [line, child, _]) = open_rows();
    let closed = lines(&[(0, "line", GREEN), (1, "next", RED)]);
    let gone = going(&open, 1);
    let was = [Some(0), Some(2), Some(3), None];
    // The frame before the click painted the rows as this one does,
    // tops one grid row apart.
    let step = child.0 - line.0;
    let was_tops: Vec<i32> = (0..=4).map(|row| line.0 + row * step).collect();
    let still = paint(
        &closed,
        Some(Fold {
            was_tops: &was_tops,
            ..fold_of(&was, &gone, 0.0)
        }),
    );
    assert_eq!(
        fills(&still, BLUE),
        [child],
        "the row going fills its place"
    );
}

#[test]
fn tops_of_another_length_are_left_for_this_frames() {
    let buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    with_view(&buffer, &[], None, |view| {
        let lines = Lines::new(view, &(0..usize::from(COLS)), 0..ROWS).expect("rows move");
        let old = Before::new(&[1, 2], &lines);
        assert_eq!(old.top(1), lines.top(1), "two tops are not these rows'");
        let tops = row_tops(view, &(0..usize::from(COLS)), 0..ROWS);
        assert_eq!(tops, lines.tops);
        let old = Before::new(&tops, &lines);
        assert_eq!(old.top(9), lines.top(4), "past the last, its bottom");
    });
}

#[test]
fn a_rows_shift_is_how_far_its_quads_are_moved() {
    let (open, [_, _, next]) = open_rows();
    let was = [Some(0), None, Some(1), Some(2)];
    let red = Position::new(0, 2);
    for at in [0.0, 1.0 / 3.0, 0.5, 1.0] {
        let fold = fold_of(&was, &[], at);
        let shift = with_view(&open, &[], None, |view| row_shift(view, &fold, red));
        let painted = fills(&paint(&open, Some(fold_of(&was, &[], at))), RED);
        assert_eq!(
            shift.map(|dy| next.0 + dy),
            painted.first().map(|fill| fill.0),
            "at {at}"
        );
    }
    let fold = fold_of(&was, &[], 0.0);
    with_view(&open, &[], None, |view| {
        assert_eq!(
            row_shift(view, &fold, red),
            Some(-18),
            "a row up at the click"
        );
        let child = Position::new(0, 1);
        assert_eq!(row_shift(view, &fold, child), None, "a row coming in");
        let outside = Position::new(COLS, 2);
        assert_eq!(row_shift(view, &fold, outside), None, "past the columns");
        let shorter = Fold {
            rows: 0..2,
            ..fold.clone()
        };
        assert_eq!(row_shift(view, &shorter, red), None, "past the rows");
    });
}
