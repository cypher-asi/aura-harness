use super::*;
use crate::chrome::Chrome;
use crate::geom::Size;
use crate::grid::{Metrics, Palette};
use crate::scene::Fill;
use crate::tab_bar::Bar;
use crate::text::TextSystem;
use ratatui::buffer::Buffer;
use ratatui::style::{Color as TermColor, Style};

const COLS: u16 = 12;
const ROWS: u16 = 8;
const GREEN: (u8, u8, u8) = (0, 160, 0);
const BLUE: (u8, u8, u8) = (0, 0, 200);
const RED: (u8, u8, u8) = (200, 0, 0);
/// A grid row at the 14 px font.
const ROW: i32 = 18;

/// The strip of these grids: its top border on row 2, two rows inside,
/// its bottom border the input's rule on row 5.
const STRIP: Rect = Rect {
    x: 0,
    y: 2,
    width: COLS,
    height: 4,
};

/// A chat panel over an input box: the chat on rows 1 to 4 on `chat`'s
/// background, the rule on row 5, the input on row 6. With `strip`, the
/// strip's borders and its rows on blue over the chat's rows 2 to 4.
fn panel(strip: bool) -> Buffer {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
    let inner = usize::from(COLS - 2);
    let edge = |left: &str, right: &str| format!("{left}{}{right}", "─".repeat(inner));
    let fill = |buffer: &mut Buffer, y: u16, (r, g, b): (u8, u8, u8)| {
        let text = format!("{:<1$}", format!("row {y}"), inner);
        let style = Style::default().bg(TermColor::Rgb(r, g, b));
        buffer.set_string(1, y, text, style);
    };
    buffer.set_string(0, 0, edge("┌", "┐"), Style::default());
    for y in 1..7 {
        buffer.set_string(0, y, format!("│{}│", " ".repeat(inner)), Style::default());
    }
    for y in 1..5 {
        fill(&mut buffer, y, GREEN);
    }
    if strip {
        // Drawn over the chat, as the strip clears its cells.
        let clear = Style::default().bg(TermColor::Reset);
        buffer.set_string(0, 2, edge("┌", "┐"), clear);
        fill(&mut buffer, 3, BLUE);
        fill(&mut buffer, 4, BLUE);
    }
    buffer.set_string(0, 5, edge("├", "┤"), Style::default());
    fill(&mut buffer, 6, RED);
    buffer.set_string(0, 7, edge("└", "┘"), Style::default());
    buffer
}

/// `f` of the view of `buffer`.
fn with_view<T>(buffer: &Buffer, f: impl FnOnce(&View<'_>) -> T) -> T {
    let palette = Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber"));
    let (bar, chrome) = (Bar::default(), Chrome::default());
    let view = View {
        size: Size::new(140.0, 220.0),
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
    f(&view)
}

/// `buffer` painted, the strip's place and the band of its rows.
fn painted(buffer: &Buffer) -> (Vec<Quad>, StripPlace, StripBand) {
    with_view(buffer, |view| {
        let mut text = TextSystem::new();
        let mut painter = Painter::default();
        painter.paint_with(view, &mut text);
        let place = StripPlace::of(view, STRIP).expect("a strip");
        let band = painter.strip_band(&place);
        (painter.scene().quads.clone(), place, band)
    })
}

/// Where the solid fills of `color` are: their tops and heights.
fn fills(quads: &[Quad], (r, g, b): (u8, u8, u8)) -> Vec<(i32, u32)> {
    let mut found: Vec<(i32, u32)> = quads
        .iter()
        .filter(|quad| quad.fill == Fill::Solid && quad.color[..3] == [r, g, b])
        .map(|quad| (quad.y, quad.h))
        .collect();
    found.sort_unstable();
    found
}

/// The thin lines across the panel: the borders and the rule.
fn across(quads: &[Quad]) -> Vec<i32> {
    let mut ys: Vec<i32> = (quads.iter())
        .filter(|quad| quad.fill == Fill::Solid && quad.h <= 3 && quad.w > quad.h)
        .map(|quad| quad.y)
        .collect();
    ys.sort_unstable();
    ys.dedup();
    ys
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

/// The top of grid row `y`, from row 1's green.
fn top(under: &[Quad], y: i32) -> i32 {
    fills(under, GREEN)[0].0 + (y - 1) * ROW
}

#[test]
fn in_place_the_strips_frame_is_left_as_painted() {
    let (quads, place, _) = painted(&panel(true));
    let (_, _, under) = painted(&panel(false));
    let mut slid = quads.clone();
    let bands = StripBands {
        strip: None,
        under: Some(&under),
    };
    place.slide(&mut slid, true, bands, 0.0);
    assert_eq!(slid, quads);
}

#[test]
fn slid_away_the_chat_under_the_strip_shows_whole() {
    let (quads, place, _) = painted(&panel(true));
    let (under_quads, _, under) = painted(&panel(false));
    let mut slid = quads.clone();
    let bands = StripBands {
        strip: None,
        under: Some(&under),
    };
    place.slide(&mut slid, true, bands, 1.0);
    assert!(fills(&slid, BLUE).is_empty(), "behind the rule");
    assert_eq!(fills(&slid, GREEN), fills(&under_quads, GREEN), "the chat");
    assert_eq!(across(&slid), across(&under_quads), "no strip border left");
}

#[test]
fn a_third_of_the_way_the_strip_rises_out_of_the_rule_over_the_chat() {
    let (quads, place, _) = painted(&panel(true));
    let (under_quads, _, under) = painted(&panel(false));
    let row = |y| top(&under_quads, y);
    let mut slid = quads.clone();
    let bands = StripBands {
        strip: None,
        under: Some(&under),
    };
    place.slide(&mut slid, true, bands, 1.0 / 3.0);
    let blue = fills(&slid, BLUE);
    // The strip's top border is drawn from the line, its rows under it.
    let line = blue.first().expect("the strip's rows show").0 - ROW;
    assert!(
        row(2) < line && line < row(5),
        "{line} between its top and the rule"
    );
    assert!(
        blue.iter()
            .all(|&(y, h)| y.saturating_add_unsigned(h) <= row(5) + ROW),
        "cut at the rule: {blue:?}"
    );
    let green = fills(&slid, GREEN);
    assert_eq!(green[..2], [(row(1), 18), (row(2), 18)], "the chat above");
    assert!(
        green
            .iter()
            .all(|&(y, h)| y.saturating_add_unsigned(h) <= line),
        "cut at the line: {green:?} {line}"
    );
}

#[test]
fn the_rule_the_input_and_the_side_borders_never_move() {
    let (quads, place, _) = painted(&panel(true));
    let (_, _, under) = painted(&panel(false));
    let bands = StripBands {
        strip: None,
        under: Some(&under),
    };
    for hidden in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let mut slid = quads.clone();
        place.slide(&mut slid, true, bands, hidden);
        assert_eq!(
            fills(&slid, RED),
            fills(&quads, RED),
            "the input at {hidden}"
        );
        assert_eq!(left_strokes(&slid), left_strokes(&quads), "at {hidden}");
        let rule = *across(&quads).last().expect("the bottom border");
        assert!(
            across(&slid).contains(&rule),
            "the bottom border at {hidden}"
        );
        let rows = across(&quads);
        let rule_row = rows[rows.len() - 2];
        assert!(across(&slid).contains(&rule_row), "the rule at {hidden}");
    }
}

#[test]
fn a_frame_without_the_strip_slides_the_strip_kept_from_the_last() {
    let (strip_quads, _, strip) = painted(&panel(true));
    let (quads, place, _) = painted(&panel(false));
    let bands = StripBands {
        strip: Some(&strip),
        under: None,
    };
    let mut start = quads.clone();
    place.slide(&mut start, false, bands, 0.0);
    assert_eq!(fills(&start, BLUE), fills(&strip_quads, BLUE), "the strip");
    assert_eq!(
        fills(&start, GREEN),
        fills(&strip_quads, GREEN),
        "over the chat"
    );

    let mut rest = quads.clone();
    place.slide(&mut rest, false, bands, 1.0);
    assert!(fills(&rest, BLUE).is_empty(), "slid away");
    assert_eq!(fills(&rest, GREEN), fills(&quads, GREEN), "the chat");
}

#[test]
fn a_frame_without_the_strip_and_none_kept_is_left_as_painted() {
    let (quads, place, _) = painted(&panel(false));
    let mut slid = quads.clone();
    place.slide(&mut slid, false, StripBands::default(), 0.5);
    assert_eq!(slid, quads);
}

#[test]
fn a_strip_with_no_rows_inside_has_no_place() {
    let flat = Rect { height: 2, ..STRIP };
    with_view(&panel(true), |view| {
        assert_eq!(StripPlace::of(view, flat), None);
        assert!(StripPlace::of(view, STRIP).is_some());
    });
}
