//! The right-click menu painted by the pixel, as a desktop menu looks:
//! a card with a 1 px border and 3 px rounded corners, a little blank
//! inside it above the first item and below the last, items taller than
//! a cell with their words in the middle, and the highlighted item lit
//! full bleed, from border to border. The sizes are the menu
//! component's (`components::menu::look`); this only lays them out in
//! pixels, and paints the card and the lit band as zui display list
//! boxes (`zui_paint::rgba_quads`), the words through the cell brush.
//!
//! The terminal UI still lays the menu out in cells and hit-tests it
//! there. A menu painted taller than its cells would put its items under
//! other cells, so the pointer over a painted menu is mapped back to the
//! cells of what is under it ([`OverlayLayer::menu_cell_at`]): an item
//! to a cell of its row, the frame and the blank to the frame's corner
//! cell, which takes a press without running anything.

use super::brush::{Brush, Look, Row};
use super::overlay::OverlayLayer;
use crate::geom::{rgba, Point, Size};
use crate::scene::Layers;
use crate::shapes::light_stroke;
use crate::zui_paint::rgba_quads;
use aura_ui_terminal::components::menu::look::{
    BORDER_WIDTH, CORNER_RADIUS, HOSTED_PAD, HOSTED_ROW_PITCH,
};
use ratatui::layout::{Position, Rect};

/// Where a menu's card is painted, in the grid's pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuFrame {
    /// The menu's cells
    area: Rect,
    left: f32,
    right: f32,
    top: f32,
    /// The blank above the first item and below the last
    pad: f32,
    /// How tall an item is
    pitch: f32,
    /// The grid's left edge and its cells' width, to find a column
    origin_x: f32,
    cell_width: f32,
}

impl MenuFrame {
    /// The menu's cells.
    #[must_use]
    pub const fn area(&self) -> Rect {
        self.area
    }

    /// How many items the menu holds: its rows inside the frame.
    fn items(&self) -> u16 {
        self.area.height.saturating_sub(2)
    }

    /// The top of item `index`.
    fn band_top(&self, index: u16) -> f32 {
        self.top + self.pad + f32::from(index) * self.pitch
    }

    fn bottom(&self) -> f32 {
        self.band_top(self.items()) + self.pad
    }

    fn contains(&self, at: Point) -> bool {
        at.x >= self.left && at.x < self.right && at.y >= self.top && at.y < self.bottom()
    }

    /// The cell of the menu a point on its card stands for.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn cell_at(&self, at: Point) -> Position {
        let corner = Position::new(self.area.x, self.area.y);
        let offset = at.y - self.top - self.pad;
        if offset < 0.0 {
            return corner;
        }
        let index = (offset / self.pitch).floor() as u16;
        if index >= self.items() {
            return corner;
        }
        let column = ((at.x - self.origin_x) / self.cell_width).floor().max(0.0) as u16;
        let column = column.clamp(self.area.x, self.area.right().saturating_sub(1));
        Position::new(column, self.area.y + 1 + index)
    }
}

/// The cards of `menus`, in the order they were drawn, on a grid whose
/// top left is `origin` and cells `cell` big, `height` pixels tall. A
/// submenu's first item lines up with its parent's item.
#[must_use]
pub fn menu_frames(menus: &[Rect], origin: Point, cell: Size, height: f32) -> Vec<MenuFrame> {
    let pad = (HOSTED_PAD * cell.height).round();
    let pitch = (HOSTED_ROW_PITCH * cell.height).round();
    let mut frames: Vec<MenuFrame> = Vec::with_capacity(menus.len());
    for &area in menus {
        let parent = frames.iter().find(|parent| {
            let first = parent.area.y + 1;
            (first..first + parent.items()).contains(&(area.y + 1))
        });
        let top = parent.map_or(origin.y + f32::from(area.y) * cell.height, |parent| {
            parent.band_top(area.y - parent.area.y) - pad
        });
        let mut frame = MenuFrame {
            area,
            left: (origin.x + f32::from(area.x) * cell.width).round(),
            right: (origin.x + f32::from(area.right()) * cell.width).round(),
            top: top.round(),
            pad,
            pitch,
            origin_x: origin.x,
            cell_width: cell.width,
        };
        let over = frame.bottom() - height;
        if over > 0.0 {
            frame.top = (frame.top - over).max(0.0);
        }
        frames.push(frame);
    }
    frames
}

impl OverlayLayer {
    /// The cell the pointer at `at` is over while a menu's card is
    /// painted there, on a grid whose top left is `origin`, cells `cell`
    /// big and `height` pixels tall; `None` off every card.
    #[must_use]
    pub fn menu_cell_at(
        &self,
        at: Point,
        origin: Point,
        cell: Size,
        height: f32,
    ) -> Option<Position> {
        let frames = menu_frames(self.menus(), origin, cell, height);
        // The card drawn last is on top.
        frames
            .iter()
            .rev()
            .find(|frame| frame.contains(at))
            .map(|frame| frame.cell_at(at))
    }
}

impl OverlayLayer {
    /// Each menu's cells and its card, `[left, top, right, bottom]` in
    /// the grid's pixels, on a grid as [`Self::menu_cell_at`] takes it.
    #[cfg(test)]
    pub fn menu_cards(&self, origin: Point, cell: Size, height: f32) -> Vec<(Rect, [f32; 4])> {
        (menu_frames(self.menus(), origin, cell, height).iter())
            .map(|frame| {
                (
                    frame.area,
                    [frame.left, frame.top, frame.right, frame.bottom()],
                )
            })
            .collect()
    }

    /// The middle of the item painted for menu cell `at`, in the grid's
    /// pixels: where the pointer goes to press it.
    #[cfg(test)]
    pub fn menu_item_point(
        &self,
        at: Position,
        origin: Point,
        cell: Size,
        height: f32,
    ) -> Option<Point> {
        let frames = menu_frames(self.menus(), origin, cell, height);
        let frame = frames.iter().rev().find(|frame| frame.area.contains(at))?;
        let index = at.y.checked_sub(frame.area.y + 1)?;
        let x = origin.x + (f32::from(at.x) + 0.5) * cell.width;
        Some(Point::new(x, frame.band_top(index) + frame.pitch / 2.0))
    }

    /// The menu whose cells hold `cell`, if one does.
    #[must_use]
    pub fn menu_over(&self, cell: Position) -> Option<Rect> {
        self.menus()
            .iter()
            .copied()
            .find(|menu| menu.contains(cell))
    }
}

/// Paint `frame`'s card into `out`, `bar` pixels below the window's top,
/// from the menu's cells as drawn in `layer`.
pub(super) fn paint_menu(
    brush: &mut Brush<'_>,
    layer: &OverlayLayer,
    frame: &MenuFrame,
    bar: f32,
    out: &mut Layers,
) {
    let area = frame.area;
    let look = |x: u16, y: u16| look_at(layer, brush, x, y);
    let (Some(edge), Some(inside)) = (look(area.x, area.y), look(area.x + 1, area.y)) else {
        return;
    };
    let border = paint_card(frame, (rgba(edge.fg), rgba(inside.bg)), bar, out);
    for index in 0..frame.items() {
        let y = area.y + 1 + index;
        let band = frame.band_top(index) + bar;
        // The frame's side cell holds the row's fill: lit, or the card's.
        let side = look_at(layer, brush, area.x, y).map_or(inside.bg, |side| side.bg);
        if side != inside.bg {
            let (left, right) = (frame.left + border, frame.right - border);
            let corners = [left, band, right, band + frame.pitch];
            out.under.extend(rgba_quads(corners, rgba(side), 0.0));
        }
        paint_item(brush, layer, frame, (y, band), out);
    }
}

/// How the cell at `x`, `y` of `layer` looks, if it is there.
fn look_at(layer: &OverlayLayer, brush: &Brush<'_>, x: u16, y: u16) -> Option<Look> {
    let cell = layer.row(y)?.get(usize::from(x))?;
    Some(Look::of(cell, brush.palette))
}

/// The card of `frame`, its border and fill in `colors`, `bar` pixels
/// down the window: the outer box in the border's colour and the fill's
/// box inside it, as zui display list boxes. Returns the border's width.
fn paint_card(
    frame: &MenuFrame,
    (edge, inside): ([u8; 4], [u8; 4]),
    bar: f32,
    out: &mut Layers,
) -> f32 {
    let line = light_stroke(frame.cell_width);
    let border = (BORDER_WIDTH * line).round().max(1.0);
    let radius = CORNER_RADIUS * line;
    let (left, right) = (frame.left, frame.right);
    let (top, bottom) = (frame.top + bar, frame.bottom() + bar);
    let corner = |pixels: f32| f32::from(round(pixels));
    let outer = [left, top, right, bottom];
    out.under.extend(rgba_quads(outer, edge, corner(radius)));
    let inner = [left + border, top + border, right - border, bottom - border];
    out.under
        .extend(rgba_quads(inner, inside, corner(radius - border)));
    border
}

/// The words of grid row `y`, an item of `frame`, in the middle of its
/// item starting `band` pixels down the window.
fn paint_item(
    brush: &mut Brush<'_>,
    layer: &OverlayLayer,
    frame: &MenuFrame,
    (y, band): (u16, f32),
    out: &mut Layers,
) {
    let Some(cells) = layer.row(y) else {
        return;
    };
    let area = frame.area;
    let columns = usize::from(area.x + 1)..usize::from(area.right().saturating_sub(1));
    let looks = brush.looks(cells);
    let row = Row {
        cells,
        looks: &looks,
    };
    let content = layer.content_in(usize::from(y), &columns);
    let mut piece = Layers::default();
    brush.piece(&mut piece, &row, columns, None, &content);
    let words = band + ((frame.pitch - brush.metrics.cell.height) / 2.0).round();
    #[allow(clippy::cast_possible_truncation)]
    out.extend_lowered(&piece, words as i32);
}

/// `pixels` as a corner radius.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn round(pixels: f32) -> u8 {
    pixels.round().clamp(0.0, f32::from(u8::MAX)) as u8
}
