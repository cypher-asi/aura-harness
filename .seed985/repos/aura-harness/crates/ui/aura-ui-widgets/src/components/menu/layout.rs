//! Where a menu goes and what of it is under the pointer, in cells: the
//! box below and right of the cell clicked, a submenu beside its row,
//! and the row a cell is on.

use super::fit::widest_inner;
use super::look;
use super::MenuRow;
use crate::themes::Theme;
use ratatui::layout::{Position, Rect};
use zui::layout::MonoMeasure;
use zui::{Key, Node};

/// The row of a menu drawn in `area` at a screen cell, between the top
/// and bottom of its frame, when one of its `len` rows is there. A row
/// takes the frame's side cells too, as its highlight does.
#[must_use]
pub fn row_at(area: Option<Rect>, len: usize, column: u16, row: u16) -> Option<usize> {
    let area = area?;
    let inner = Rect {
        x: area.x,
        y: area.y + 1,
        width: area.width,
        height: area.height.saturating_sub(2),
    };
    if !inner.contains(Position::new(column, row)) {
        return None;
    }
    let index = usize::from(row - inner.y);
    (index < len).then_some(index)
}

/// The width and height of a box holding `rows`, kept within `screen`:
/// as wide as its widest row with the comfortable spacing, at least
/// zui's `size.menu-min-width` while the screen has the room
/// (`look::MIN_WIDTH` inside the frame), and no wider than the screen.
fn box_size(screen: Rect, rows: &[MenuRow]) -> (u16, u16) {
    let width = laid_width(screen.width, widest_inner(rows) + 2).min(screen.width);
    let height = u16::try_from(rows.len() + 2)
        .unwrap_or(u16::MAX)
        .min(screen.height);
    (width, height)
}

/// The width zui lays a menu's box out at, `natural` columns of rows and
/// frame on a screen `room` columns wide: the kit's `menu` rule under the
/// design system's sizes.
fn laid_width(room: u16, natural: usize) -> u16 {
    thread_local! {
        static SIZES: zui::Theme = crate::zui_look::theme(&Theme::default());
    }
    let card = Node::column()
        .key("menu")
        .class(zui::kit::menu::CLASS)
        .child(Node::text(" ".repeat(natural)));
    let root = Node::stack().child(card);
    let area = zui::Rect::new(0.0, 0.0, f32::from(room), 1.0);
    let frame = SIZES.with(|theme| zui::render(&root, theme, area, &MonoMeasure::CELLS));
    let width = frame.bounds(&Key::from("menu")).w.round();
    // Saturating: the width is a whole number of cells.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let width = width.clamp(0.0, f32::from(u16::MAX)) as u16;
    width
}

/// Where a menu of `rows` opened at `anchor` goes on `screen`: below and
/// right of the cell, moved left to stay on screen, and above the cell
/// when there is no room below.
#[must_use]
pub fn place_menu(anchor: Position, screen: Rect, rows: &[MenuRow]) -> Rect {
    let size = box_size(screen, rows);
    place(anchor, screen, size, size.1)
}

/// Where a menu of `rows` opened at `anchor` goes on `screen` when the
/// front end paints it by the pixel (`MenuHosting::frame`), as a card
/// taller than its cells (`look::HOSTED_ROW_PITCH`): as [`place_menu`],
/// but the room below and the move above the cell go by the rows the
/// card covers ([`card_rows`]), so the card stays on screen and, above
/// the cell, ends at its top rather than over it.
#[must_use]
pub fn place_hosted_menu(anchor: Position, screen: Rect, rows: &[MenuRow]) -> Rect {
    let size = box_size(screen, rows);
    let tall = card_rows(rows.len()).min(screen.height);
    place(anchor, screen, size, tall)
}

/// The screen rows a card of `len` rows covers where the front end
/// paints the menu by the pixel: its rows at `look::HOSTED_ROW_PITCH`
/// and the blank above and below them, rounded up to whole rows.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn card_rows(len: usize) -> u16 {
    let len = u16::try_from(len).unwrap_or(u16::MAX);
    let rows = 2.0 * look::HOSTED_PAD + f32::from(len) * look::HOSTED_ROW_PITCH;
    // A whole number of rows, at most `u16::MAX` rows of a cell each.
    rows.ceil().clamp(0.0, f32::from(u16::MAX)) as u16
}

/// A box `width` by `height` cells opened at `anchor` on `screen`, below
/// the cell when `tall` rows fit there, else ending `tall` rows above it.
fn place(anchor: Position, screen: Rect, (width, height): (u16, u16), tall: u16) -> Rect {
    let x = anchor
        .x
        .min(screen.right().saturating_sub(width))
        .max(screen.x);
    let below = anchor.y.saturating_add(1);
    let y = if below.saturating_add(tall.max(height)) <= screen.bottom() {
        below
    } else {
        anchor
            .y
            .saturating_sub(tall.max(height))
            .max(screen.y)
            .min(screen.bottom().saturating_sub(height))
    };
    Rect::new(x, y, width, height)
}

/// Where the submenu of `rows` goes beside the menu drawn in `menu`, its
/// first entry on screen row `row`: right of the menu, else left of it,
/// else as far right as it fits, over the menu; moved up to stay on
/// screen.
#[must_use]
pub fn place_submenu(menu: Rect, row: u16, screen: Rect, rows: &[MenuRow]) -> Rect {
    let (width, height) = box_size(screen, rows);
    let x = if menu.right().saturating_add(width) <= screen.right() {
        menu.right()
    } else if menu.x.saturating_sub(screen.x) >= width {
        menu.x - width
    } else {
        screen.right().saturating_sub(width)
    };
    let y = row
        .saturating_sub(1)
        .min(screen.bottom().saturating_sub(height))
        .max(screen.y);
    Rect::new(x, y, width, height)
}

/// The screen row of row `index` of a menu drawn in `area`, for its
/// submenu to start on.
#[must_use]
pub fn row_y(area: Rect, index: usize) -> u16 {
    area.y
        .saturating_add(1)
        .saturating_add(u16::try_from(index).unwrap_or(u16::MAX))
}
