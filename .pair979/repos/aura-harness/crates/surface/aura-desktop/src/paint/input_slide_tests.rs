use super::*;
use crate::chrome::Chrome;
use crate::geom::Size;
use crate::grid::{Metrics, Palette};
use crate::scene::{CellPx, Fill, GlyphKind, Motion};
use crate::tab_bar::Bar;
use crate::text::TextSystem;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color as TermColor, Style};

const COLS: u16 = 12;
const ROWS: u16 = 7;
const GREEN: (u8, u8, u8) = (0, 160, 0);
const BLUE: (u8, u8, u8) = (0, 0, 200);
const RED: (u8, u8, u8) = (200, 0, 0);
const YELLOW: (u8, u8, u8) = (200, 200, 0);
/// A grid row at the 14 px font.
const ROW: i32 = 18;

/// The Chat column of these grids: the body from row 1, the bottom
/// border on row 5, over a footer on row 6.
fn slot(rule: Option<u16>) -> InputSlot {
    InputSlot {
        x: 0,
        width: COLS,
        body: 1,
        rule,
        bottom: 5,
    }
}

/// A column framed by borders, `rows` of text inside on their own
/// backgrounds, a rule on `rule` when there is one.
fn column(rows: &[(u16, (u8, u8, u8))], rule: Option<u16>) -> Buffer {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    let inner = usize::from(COLS - 2);
    let edge = |left: &str, right: &str| format!("{left}{}{right}", "─".repeat(inner));
    buffer.set_string(0, 0, edge("┌", "┐"), Style::default());
    for y in 1..5 {
        buffer.set_string(0, y, format!("│{}│", " ".repeat(inner)), Style::default());
    }
    if let Some(rule) = rule {
        buffer.set_string(0, rule, edge("├", "┤"), Style::default());
    }
    buffer.set_string(0, 5, edge("└", "┘"), Style::default());
    buffer.set_string(0, 6, "footer", Style::default());
    for &(y, (r, g, b)) in rows {
        let text = format!("{:<1$}", format!("row {y}"), inner);
        let style = Style::default().bg(TermColor::Rgb(r, g, b));
        buffer.set_string(1, y, text, style);
    }
    buffer
}

/// The chat's layout: two rows of chat, the rule, a row of input.
fn chat() -> Buffer {
    column(&[(1, GREEN), (2, BLUE), (4, RED)], Some(3))
}

/// The terminal's layout: four rows of output down to the bottom.
fn terminal() -> Buffer {
    column(&[(1, YELLOW), (2, YELLOW), (3, YELLOW), (4, YELLOW)], None)
}

/// `buffer` painted, its place for `slot`, and the place's band.
fn painted(buffer: &Buffer, slot: InputSlot) -> (Vec<Quad>, InputPlace, Option<InputBand>) {
    let palette = Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber"));
    let (bar, chrome) = (Bar::default(), Chrome::default());
    let view = View {
        size: Size::new(140.0, 200.0),
        cells: &buffer.content,
        cols: COLS,
        rows: ROWS,
        prose: &[],
        content: &[],
        panes: &[],
        bands: &[],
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
        fold: None,
        chat: None,
    };
    let mut text = TextSystem::new();
    let mut painter = Painter::default();
    painter.paint_with(&view, &mut text);
    let place = InputPlace::of(&view, slot).expect("a column");
    let band = painter.input_band(&place);
    (painter.scene().quads.clone(), place, band)
}

/// Where the solid fills of `color` are: their tops and heights.
fn fills(quads: &[Quad], (r, g, b): (u8, u8, u8)) -> Vec<(i32, u32)> {
    quads
        .iter()
        .filter(|quad| quad.fill == Fill::Solid && quad.color[..3] == [r, g, b])
        .map(|quad| (quad.y, quad.h))
        .collect()
}

/// The upright strokes down the left border.
fn left_strokes(quads: &[Quad]) -> Vec<Quad> {
    let mut strokes: Vec<Quad> = quads
        .iter()
        .copied()
        .filter(|quad| quad.h > quad.w && quad.x < 8 + 8)
        .filter(|quad| quad.fill == Fill::Solid)
        .collect();
    strokes.sort_by_key(|quad| (quad.y, quad.x));
    strokes
}

/// The top of grid row `y` in `quads`, from row 1's fill of `color`.
fn top(quads: &[Quad], color: (u8, u8, u8), y: i32) -> i32 {
    fills(quads, color)[0].0 + (y - 1) * ROW
}

#[test]
fn a_chat_frame_at_rest_is_left_as_painted() {
    let (quads, place, band) = painted(&chat(), slot(Some(3)));
    let mut slid = quads.clone();
    place.slide(&mut slid, band.as_ref(), 0.0);
    assert_eq!(slid, quads);
    assert!(place.shows_box());
}

#[test]
fn half_way_the_chat_and_the_box_are_half_way_down() {
    let (quads, place, band) = painted(&chat(), slot(Some(3)));
    let row = |y| top(&quads, GREEN, y);
    let mut slid = quads.clone();
    place.slide(&mut slid, band.as_ref(), 0.5);
    assert_eq!(fills(&slid, GREEN), [(row(2), 18)], "a row lower");
    assert_eq!(fills(&slid, BLUE), [(row(3), 18)], "its bottom on the line");
    let red = fills(&slid, RED);
    assert_eq!(red.len(), 1, "{red:?}");
    assert_eq!(red[0].0, row(5), "the box a row lower");
    assert!(red[0].1 < 18, "cut at the bottom border's stroke: {red:?}");
    assert_eq!(left_strokes(&slid), left_strokes(&quads), "borders stay");
}

#[test]
fn slid_away_the_box_is_behind_the_bottom_border() {
    let (quads, place, band) = painted(&chat(), slot(Some(3)));
    let row = |y| top(&quads, GREEN, y);
    let mut slid = quads.clone();
    place.slide(&mut slid, band.as_ref(), 1.0);
    assert!(fills(&slid, RED).is_empty(), "the box is out of view");
    assert_eq!(fills(&slid, GREEN), [(row(3), 18)]);
    assert_eq!(fills(&slid, BLUE), [(row(4), 18)], "its bottom on the line");
    assert_eq!(left_strokes(&slid), left_strokes(&quads), "borders stay");
}

#[test]
fn a_terminal_frame_slides_the_band_kept_from_the_chat() {
    let (chat_quads, chat_place, band) = painted(&chat(), slot(Some(3)));
    let band = band.expect("the chat draws the box");
    let (quads, place, none) = painted(&terminal(), slot(None));
    assert!(none.is_none() && !place.shows_box());
    assert!(place.same_column(&chat_place));
    let row = |y| top(&quads, YELLOW, y);

    let mut rest = quads.clone();
    place.slide(&mut rest, Some(&band), 1.0);
    assert!(fills(&rest, RED).is_empty(), "slid away");
    assert_eq!(fills(&rest, YELLOW), fills(&quads, YELLOW), "the terminal");

    let mut start = quads.clone();
    place.slide(&mut start, Some(&band), 0.0);
    assert_eq!(
        fills(&start, YELLOW),
        [(row(1), 18), (row(2), 18)],
        "the last two rows of output, raised over the box"
    );
    assert_eq!(fills(&start, RED), fills(&chat_quads, RED), "the box");

    let mut half = quads.clone();
    place.slide(&mut half, Some(&band), 0.5);
    assert_eq!(fills(&half, YELLOW).len(), 3, "a row of the box gone");
    assert_eq!(fills(&half, RED)[0].0, row(5));
    assert_eq!(left_strokes(&half), left_strokes(&quads), "borders stay");
}

#[test]
fn a_terminal_frame_without_a_band_is_left_as_painted() {
    let (quads, place, _) = painted(&terminal(), slot(None));
    let mut slid = quads.clone();
    place.slide(&mut slid, None, 0.5);
    assert_eq!(slid, quads);
}

#[test]
fn a_spinner_in_the_box_moves_and_is_cut_with_it() {
    let (quads, place, _) = painted(&chat(), slot(Some(3)));
    let red = fills(&quads, RED)[0].0;
    let cell = CellPx::of(crate::geom::Rectangle::new(
        crate::geom::Point::new(20.0, red as f32),
        Size::new(8.0, 18.0),
    ));
    let spinner = Quad {
        motion: Motion::Glyph {
            kind: GlyphKind::Spinner(0),
            cell,
            color: [255; 4],
            clip: None,
        },
        ..Quad::solid(20.0, red as f32 + 4.0, 28.0, red as f32 + 14.0, [255; 4]).expect("a quad")
    };
    let mut slid = vec![spinner];
    let band = place.band(&slid);
    place.slide(&mut slid, band.as_ref(), 0.5);
    let [moved] = slid[..] else {
        panic!("{slid:?}");
    };
    assert_eq!(moved.y, spinner.y + ROW, "a row lower");
    let Motion::Glyph { cell: at, clip, .. } = moved.motion else {
        panic!("{moved:?}");
    };
    assert_eq!(at.y, cell.y + ROW * 256, "stamped where it moved to");
    assert!(clip.is_some(), "and cut where the band is");
}

#[test]
fn another_column_is_not_the_same_column() {
    let (_, place, _) = painted(&chat(), slot(Some(3)));
    let (_, other, _) = painted(
        &chat(),
        InputSlot {
            bottom: 4,
            ..slot(Some(3))
        },
    );
    assert!(!place.same_column(&other));
}
