// Quad sizes are a few pixels: no wrap.
#![allow(clippy::cast_possible_wrap)]

use super::super::{Brush, Row};
use crate::geom::rgba;
use crate::grid::{Metrics, Palette};
use crate::scene::{Fill, Layers, Quad};
use crate::text::TextSystem;
use aura_ui::design::ICON_BUTTON_RADIUS;
use aura_ui_terminal::components::{Button, ButtonContent};
use aura_ui_terminal::design::ButtonSize;
use aura_ui_terminal::{Icon, Theme};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color as TermColor, Style};

const COLS: u16 = 12;

fn theme() -> Theme {
    Theme::by_name("cyber")
}

/// A row with `button` written hosted from column `x`, on `row_bg`.
fn row_with(button: &Button, x: u16, row_bg: Option<TermColor>) -> Buffer {
    let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, 1));
    let fill = row_bg.map_or_else(Style::default, |bg| Style::default().bg(bg));
    buffer.set_style(buffer.area, fill);
    buffer.set_string(0, 0, "ab", fill);
    buffer.set_string(x, 0, button.text(true), fill.patch(button.style(&theme())));
    buffer
}

/// `buffer`'s row painted whole, `cell_h` pixels tall, and the looks of
/// its cells.
fn paint(text: &mut TextSystem, buffer: &Buffer, cell_h: f32) -> (Layers, Vec<[u8; 4]>) {
    paint_with(text, buffer, cell_h, &[])
}

/// [`paint`], the columns `content` set in the content face.
fn paint_with(
    text: &mut TextSystem,
    buffer: &Buffer,
    cell_h: f32,
    content: &[std::ops::Range<usize>],
) -> (Layers, Vec<[u8; 4]>) {
    let base = Metrics::new(14.0);
    let mut brush = Brush {
        text,
        metrics: Metrics {
            cell: crate::geom::Size::new(base.cell.width, cell_h),
            ..base
        },
        palette: Palette::from_theme(&theme()),
        origin: 0.0,
        corner: 0,
    };
    let cells = &buffer.content;
    let looks = brush.looks(cells);
    let mut out = Layers::default();
    let row = Row {
        cells,
        looks: &looks,
    };
    brush.piece(&mut out, &row, 0..cells.len(), None, content);
    (out, looks.iter().map(|look| rgba(look.bg)).collect())
}

fn solids(quads: &[Quad]) -> Vec<Quad> {
    quads
        .iter()
        .copied()
        .filter(|q| q.fill == Fill::Solid)
        .collect()
}

/// The middle of the pixels the mask quads cover, across and down.
fn ink_middle(quads: &[Quad]) -> (f32, f32) {
    let masks: Vec<&Quad> = quads.iter().filter(|q| q.fill == Fill::Mask).collect();
    assert!(!masks.is_empty(), "the icon is drawn");
    let left = masks.iter().map(|q| q.x).min().unwrap();
    let right = masks.iter().map(|q| q.x + q.w as i32).max().unwrap();
    let top = masks.iter().map(|q| q.y).min().unwrap();
    let bottom = masks.iter().map(|q| q.y + q.h as i32).max().unwrap();
    ((left + right) as f32 / 2.0, (top + bottom) as f32 / 2.0)
}

/// The pixel middle of cells `columns`, across, and of a row `cell_h`
/// tall, down.
fn middle_of(columns: std::ops::Range<u16>, cell_h: f32) -> (f32, f32) {
    let width = Metrics::new(14.0).cell.width;
    let across = (f32::from(columns.start) + f32::from(columns.end)) * width / 2.0;
    (across, cell_h / 2.0)
}

fn assert_near(got: (f32, f32), want: (f32, f32), what: &str) {
    assert!(
        (got.0 - want.0).abs() <= 1.0 && (got.1 - want.1).abs() <= 1.0,
        "{what}: {got:?} is not {want:?}"
    );
}

/// The square's side at the default font.
const SIDE: u32 = 28;

#[test]
fn a_lit_small_button_is_one_square_fill_with_its_icon_in_the_middle() {
    let mut text = TextSystem::new();
    let button = Button::new(ButtonContent::Icon(Icon::Close), ButtonSize::Small).with_hover(true);
    let buffer = row_with(&button, 4, None);
    let (out, looks) = paint(&mut text, &buffer, 18.0);
    let [square] = solids(&out.under)[..] else {
        panic!("one fill, no cell backgrounds: {:?}", solids(&out.under));
    };
    assert_eq!((square.w, square.h), (SIDE, SIDE), "{square:?}");
    assert_eq!(square.color, looks[5], "the button's hover fill");
    assert_eq!(square.radius, ICON_BUTTON_RADIUS, "rounded: {square:?}");
    let square_middle = (
        square.x as f32 + SIDE as f32 / 2.0,
        square.y as f32 + SIDE as f32 / 2.0,
    );
    assert_near(square_middle, middle_of(4..7, 18.0), "the square");
    assert_near(ink_middle(&out.under), square_middle, "the icon");
}

#[test]
fn a_lit_square_button_is_the_same_square_as_a_small_one() {
    let mut text = TextSystem::new();
    let button = Button::square(Icon::Home).with_hover(true);
    let buffer = row_with(&button, 4, None);
    let (out, _) = paint(&mut text, &buffer, 18.0);
    let [square] = solids(&out.under)[..] else {
        panic!("one fill: {:?}", solids(&out.under));
    };
    assert_eq!((square.w, square.h), (SIDE, SIDE), "{square:?}");
    assert_eq!(square.radius, ICON_BUTTON_RADIUS, "rounded: {square:?}");
    let square_middle = (
        square.x as f32 + SIDE as f32 / 2.0,
        square.y as f32 + SIDE as f32 / 2.0,
    );
    assert_near(square_middle, middle_of(4..6, 18.0), "the square");
    assert_near(ink_middle(&out.under), square_middle, "the icon");
}

#[test]
fn a_resting_button_has_no_fill_and_its_icon_centred_on_its_cells() {
    let mut text = TextSystem::new();
    let button = Button::new(ButtonContent::Icon(Icon::Archive), ButtonSize::Small);
    let buffer = row_with(&button, 3, None);
    let (out, _) = paint(&mut text, &buffer, 18.0);
    assert!(solids(&out.under).is_empty(), "{:?}", solids(&out.under));
    let width = u16::try_from(button.width()).unwrap();
    assert_near(
        ink_middle(&out.under),
        middle_of(3..3 + width, 18.0),
        "the icon",
    );
}

#[test]
fn a_resting_button_on_a_filled_row_takes_the_rows_fill() {
    let mut text = TextSystem::new();
    let button = Button::new(ButtonContent::Icon(Icon::Close), ButtonSize::Small);
    let row_bg = TermColor::Rgb(40, 40, 90);
    // The design system's button style has no fill at rest, so its cells
    // keep the row's.
    let buffer = row_with(&button, 4, Some(row_bg));
    let (out, looks) = paint(&mut text, &buffer, 18.0);
    let [fill] = solids(&out.under)[..] else {
        panic!("the row's one fill: {:?}", solids(&out.under));
    };
    assert_eq!(fill.color, looks[0]);
    assert_eq!(fill.x, 0);
}

#[test]
fn a_taller_row_keeps_the_fonts_square_in_its_middle() {
    let mut text = TextSystem::new();
    let button = Button::new(ButtonContent::Icon(Icon::Close), ButtonSize::Small).with_hover(true);
    let buffer = row_with(&button, 4, None);
    let (out, _) = paint(&mut text, &buffer, 30.0);
    let [square] = solids(&out.under)[..] else {
        panic!("one fill: {:?}", solids(&out.under));
    };
    assert_eq!((square.w, square.h), (SIDE, SIDE), "{square:?}");
    let down = square.y as f32 + SIDE as f32 / 2.0;
    assert!((down - 15.0).abs() <= 1.0, "{square:?}");
}

#[test]
fn unmarked_cells_paint_as_cells() {
    let mut text = TextSystem::new();
    let button = Button::new(ButtonContent::Icon(Icon::Close), ButtonSize::Small).with_hover(true);
    let mut buffer = row_with(&button, 4, None);
    aura_ui_terminal::components::clear_button_marks(&mut buffer);
    let (out, _) = paint(&mut text, &buffer, 18.0);
    let [cells] = solids(&out.under)[..] else {
        panic!("the cells' fill: {:?}", solids(&out.under));
    };
    assert_eq!(cells.h, 18, "a cell's height, not the square's: {cells:?}");
}

/// The left edge of the icon ink among `quads`.
fn ink_left(quads: &[Quad]) -> i32 {
    let masks = quads.iter().filter(|q| q.fill == Fill::Mask);
    masks.map(|q| q.x).min().expect("the icon is drawn")
}

#[test]
fn a_lit_small_buttons_fill_keeps_off_the_icon_of_the_one_beside_it() {
    // Heading actions, such as the to-do drawer's, sit side by side.
    let mut text = TextSystem::new();
    let lit = Button::new(ButtonContent::Icon(Icon::Maximize), ButtonSize::Small).with_hover(true);
    let rest = Button::new(ButtonContent::Icon(Icon::Subtract), ButtonSize::Small);
    let next = 4 + u16::try_from(lit.width()).unwrap();
    let mut buffer = row_with(&lit, 4, None);
    let style = Style::default().patch(rest.style(&theme()));
    buffer.set_string(next, 0, rest.text(true), style);
    let (out, _) = paint(&mut text, &buffer, 18.0);
    let [square] = solids(&out.under)[..] else {
        panic!("one fill: {:?}", solids(&out.under));
    };
    let alone = row_with(&rest, next, None);
    let (beside, _) = paint(&mut text, &alone, 18.0);
    let right = square.x + SIDE as i32;
    assert!(
        right < ink_left(&beside.under),
        "{square:?} reaches the next icon"
    );
}

fn more(hovered: bool) -> Button {
    Button::new(ButtonContent::Label("+3 more".into()), ButtonSize::Small).with_hover(hovered)
}

#[test]
fn a_lit_text_button_is_the_icon_squares_height_and_corners() {
    let mut text = TextSystem::new();
    for cell_h in [18.0, 30.0] {
        let buffer = row_with(&more(true), 2, None);
        let (out, looks) = paint(&mut text, &buffer, cell_h);
        let [fill] = solids(&out.under)[..] else {
            panic!("one fill: {:?}", solids(&out.under));
        };
        assert_eq!(fill.h, SIDE, "{cell_h}: {fill:?}");
        assert_eq!(fill.radius, ICON_BUTTON_RADIUS, "rounded: {fill:?}");
        assert_eq!(fill.color, looks[3], "the button's hover fill");
        let down = fill.y as f32 + SIDE as f32 / 2.0;
        assert!((down - cell_h / 2.0).abs() <= 1.0, "{cell_h}: {fill:?}");
        let width = Metrics::new(14.0).cell.width;
        assert!(fill.x as f32 <= 2.0 * width, "covers its cells: {fill:?}");
        assert!((fill.x + fill.w as i32) as f32 >= 11.0 * width, "{fill:?}");
        assert!(!out.over.is_empty(), "its words are still drawn");
    }
}

#[test]
fn a_resting_text_button_has_no_fill() {
    let mut text = TextSystem::new();
    let buffer = row_with(&more(false), 2, None);
    let (out, _) = paint(&mut text, &buffer, 18.0);
    assert!(solids(&out.under).is_empty(), "{:?}", solids(&out.under));
    assert!(!out.over.is_empty(), "its words are drawn");
}

/// The fill of `buttons` written side by side from column 0, a column
/// apart, with the one at `lit` under the pointer.
fn lit_fill(text: &mut TextSystem, buttons: &[Button], lit: usize) -> Quad {
    let mut buffer = Buffer::empty(Rect::new(0, 0, 24, 1));
    let mut x = 0;
    for (at, button) in buttons.iter().enumerate() {
        let button = button.clone().with_hover(at == lit);
        buffer.set_string(x, 0, button.text(true), button.style(&theme()));
        x += u16::try_from(button.width()).unwrap() + 1;
    }
    let (out, _) = paint(text, &buffer, 18.0);
    let [fill] = solids(&out.under)[..] else {
        panic!("one fill: {:?}", solids(&out.under));
    };
    fill
}

#[test]
fn a_row_of_mixed_buttons_leaves_the_same_gap_between_every_fill() {
    let mut text = TextSystem::new();
    let icon = |icon| Button::new(ButtonContent::Icon(icon), ButtonSize::Small);
    let buttons = [more(false), icon(Icon::Maximize), icon(Icon::Subtract)];
    let fills: Vec<Quad> = (0..buttons.len())
        .map(|lit| lit_fill(&mut text, &buttons, lit))
        .collect();
    let gaps: Vec<i32> = fills
        .windows(2)
        .map(|pair| pair[1].x - (pair[0].x + pair[0].w as i32))
        .collect();
    assert!(gaps.iter().all(|&gap| gap > 0), "apart: {gaps:?}");
    assert!((gaps[0] - gaps[1]).abs() <= 1, "even: {gaps:?}");
    assert!(fills.iter().all(|fill| fill.h == SIDE), "{fills:?}");
}

fn labelled_copy(hovered: bool) -> Button {
    let content = ButtonContent::IconLabel(Icon::Copy, "Copy".into());
    Button::new(content, ButtonSize::Small).with_hover(hovered)
}

/// The pixel span of `column`, across.
fn column_span(column: u16) -> (f32, f32) {
    let width = Metrics::new(14.0).cell.width;
    (f32::from(column) * width, f32::from(column + 1) * width)
}

/// Where `labelled_copy` written from column 2 has its icon and its
/// label's first letter: after its padding, and the icon column and
/// `ICON_GAP` past that.
fn copy_columns() -> (u16, u16) {
    use aura_ui_terminal::design::{ICON_COLUMNS, ICON_GAP};
    let icon = 2 + u16::try_from(ButtonSize::Small.padding()).unwrap();
    (icon, icon + u16::try_from(ICON_COLUMNS + ICON_GAP).unwrap())
}

#[test]
fn a_copy_buttons_icon_leaves_a_blank_gap_before_its_label() {
    let mut text = TextSystem::new();
    let buffer = row_with(&labelled_copy(false), 2, None);
    let (icon, label) = copy_columns();
    assert_eq!(buffer[(icon, 0)].symbol(), Icon::Copy.hosted());
    assert_eq!(buffer[(label, 0)].symbol(), "C");
    let (out, _) = paint(&mut text, &buffer, 18.0);
    let (gap_left, gap_right) = column_span(label - 1);
    let inks: Vec<&Quad> = (out.under.iter().chain(&out.over))
        .filter(|q| q.fill == Fill::Mask)
        .collect();
    assert!(inks.len() > 1, "the icon and the label are drawn");
    for ink in inks {
        let (left, right) = (ink.x as f32, (ink.x + ink.w as i32) as f32);
        assert!(
            right <= gap_left + 0.5 || left >= gap_right - 0.5,
            "{ink:?} inks the gap {gap_left}..{gap_right}"
        );
    }
}

#[test]
fn a_lit_copy_button_lights_its_icon_the_gap_and_its_label() {
    let mut text = TextSystem::new();
    let button = labelled_copy(true);
    let buffer = row_with(&button, 2, None);
    let (out, looks) = paint(&mut text, &buffer, 18.0);
    let [fill] = solids(&out.under)[..] else {
        panic!("one fill: {:?}", solids(&out.under));
    };
    let (icon, label) = copy_columns();
    assert_eq!(fill.color, looks[usize::from(label - 1)], "the hover fill");
    assert_eq!(fill.radius, ICON_BUTTON_RADIUS, "rounded: {fill:?}");
    let last = 2 + u16::try_from(button.width()).unwrap() - 1;
    assert!(fill.x as f32 <= column_span(icon).0, "{fill:?}");
    let right = (fill.x + fill.w as i32) as f32;
    assert!(right >= column_span(last).1, "{fill:?} reaches past `Copy`");
}

/// `labelled_copy` written from column 2 with its words `Copy` as
/// content-face text, as a queued message's Send Now is: those cells
/// as the frame's regions leave them, their tag taken out into a content
/// run, in place of the button's; and their columns.
fn content_copy(hovered: bool) -> (Buffer, std::ops::Range<usize>) {
    let mut buffer = row_with(&labelled_copy(hovered), 2, None);
    let (_, label) = copy_columns();
    for x in label..label + 4 {
        buffer[(x, 0)].underline_color = ratatui::style::Color::Reset;
    }
    let start = usize::from(label);
    (buffer, start..start + 4)
}

/// The left edges of the glyphs `out` inks.
fn glyph_lefts(out: &Layers) -> Vec<i32> {
    (out.under.iter().chain(&out.over))
        .filter(|q| q.fill == Fill::Mask)
        .map(|q| q.x)
        .collect()
}

#[test]
fn a_lit_button_with_content_face_words_keeps_its_one_rounded_fill() {
    let mut text = TextSystem::new();
    let (buffer, words) = content_copy(true);
    let (out, looks) = paint_with(&mut text, &buffer, 18.0, std::slice::from_ref(&words));
    let [fill] = solids(&out.under)[..] else {
        panic!("one fill, no cell backgrounds: {:?}", solids(&out.under));
    };
    assert_eq!(fill.h, SIDE, "{fill:?}");
    assert_eq!(fill.radius, ICON_BUTTON_RADIUS, "rounded: {fill:?}");
    assert_eq!(fill.color, looks[words.start], "the button's hover fill");
    let (icon, _) = copy_columns();
    assert!(fill.x as f32 <= column_span(icon).0, "{fill:?}");
    let right = (fill.x + fill.w as i32) as f32;
    let last = u16::try_from(words.end).unwrap() - 1;
    assert!(right >= column_span(last).1, "{fill:?} reaches past `Copy`");
    let (mono, _) = paint(&mut text, &row_with(&labelled_copy(true), 2, None), 18.0);
    assert_ne!(glyph_lefts(&out), glyph_lefts(&mono), "in the content face");
}

#[test]
fn a_resting_button_with_content_face_words_has_no_fill() {
    let mut text = TextSystem::new();
    let (buffer, words) = content_copy(false);
    let (out, _) = paint_with(&mut text, &buffer, 18.0, &[words]);
    assert!(solids(&out.under).is_empty(), "{:?}", solids(&out.under));
    assert!(!out.over.is_empty(), "its words are drawn");
}
