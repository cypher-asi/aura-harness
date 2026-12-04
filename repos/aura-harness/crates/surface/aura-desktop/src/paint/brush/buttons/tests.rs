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
    brush.piece(&mut out, &row, 0..cells.len(), None, &[]);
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
    aura_ui_terminal::components::clear_icon_button_marks(&mut buffer);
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

/// A boxed text button reading `local`, lit or not.
fn local(hovered: bool) -> Button {
    Button::new(ButtonContent::Label("local".into()), ButtonSize::Small)
        .boxed()
        .with_hover(hovered)
}

#[test]
fn a_lit_text_button_is_one_box_as_tall_as_the_icon_square_across_its_columns() {
    let mut text = TextSystem::new();
    let button = local(true);
    let buffer = row_with(&button, 2, None);
    let (out, looks) = paint(&mut text, &buffer, 18.0);
    let [lit] = solids(&out.under)[..] else {
        panic!("one fill, no cell backgrounds: {:?}", solids(&out.under));
    };
    let cell_w = Metrics::new(14.0).cell.width;
    let width = u16::try_from(button.width()).unwrap();
    assert_eq!(lit.h, SIDE, "the icon square's height: {lit:?}");
    assert_eq!(lit.radius, ICON_BUTTON_RADIUS, "rounded: {lit:?}");
    assert_eq!(lit.color, looks[3], "the button's hover fill");
    let left = (2.0 * cell_w).round();
    assert!((lit.x as f32 - left).abs() < f32::EPSILON, "{lit:?}");
    let right = (f32::from(2 + width) * cell_w).round();
    let reach = (lit.x + lit.w as i32) as f32;
    assert!(
        (reach - right).abs() < f32::EPSILON,
        "across its columns: {lit:?}"
    );
    let down = lit.y as f32 + SIDE as f32 / 2.0;
    assert!((down - 9.0).abs() <= 1.0, "centred on the row: {lit:?}");
    assert!(
        out.over.iter().any(|q| q.fill == Fill::Mask),
        "its words are still drawn"
    );
}

#[test]
fn a_resting_text_button_has_no_fill_and_keeps_its_words() {
    let mut text = TextSystem::new();
    let buffer = row_with(&local(false), 2, None);
    let (out, _) = paint(&mut text, &buffer, 18.0);
    assert!(solids(&out.under).is_empty(), "{:?}", solids(&out.under));
    assert!(out.over.iter().any(|q| q.fill == Fill::Mask));
}

#[test]
fn a_text_button_and_an_icon_button_light_to_the_same_height_and_corners() {
    let mut text = TextSystem::new();
    let (words, _) = paint(&mut text, &row_with(&local(true), 2, None), 18.0);
    let icon = Button::new(ButtonContent::Icon(Icon::Close), ButtonSize::Small).with_hover(true);
    let (glyph, _) = paint(&mut text, &row_with(&icon, 2, None), 18.0);
    let (words, glyph) = (solids(&words.under), solids(&glyph.under));
    assert_eq!(
        (words[0].y, words[0].h, words[0].radius, words[0].color),
        (glyph[0].y, glyph[0].h, glyph[0].radius, glyph[0].color)
    );
}

#[test]
fn an_unboxed_or_cleared_text_button_paints_as_cells() {
    let mut text = TextSystem::new();
    let plain =
        Button::new(ButtonContent::Label("local".into()), ButtonSize::Small).with_hover(true);
    let mut cleared = row_with(&local(true), 2, None);
    aura_ui_terminal::components::clear_icon_button_marks(&mut cleared);
    for buffer in [row_with(&plain, 2, None), cleared] {
        let (out, _) = paint(&mut text, &buffer, 18.0);
        let [cells] = solids(&out.under)[..] else {
            panic!("the cells' fill: {:?}", solids(&out.under));
        };
        assert_eq!(cells.h, 18, "a cell's height: {cells:?}");
    }
}
