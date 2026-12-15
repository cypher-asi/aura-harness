//! The overview's node trees: the row (a thumbnail, or a numbered
//! placeholder, per desktop with its number under it, and the `+` card),
//! faded as far as the overview is open; and over it the hover ring and
//! the tab bar's backdrop, never faded. Every piece is placed where the
//! row's layout ([`Row`]) put it, so a click lands on what is drawn. The
//! one hover ring marks a desktop's thumbnail and the `+` card alike, so
//! the two are hovered the same way. No ring marks the desktop in front:
//! it is the larger one.

use super::compose::Look;
use super::layout::{Row, Spot};
use crate::geom::{Point, Rectangle, Size};
use crate::shapes::icon::line_width;
use crate::zui_paint::icon_square;
use zui::component::Cursor;
use zui::{Key, Node, Rect};

/// The name of the `+` card's icon ([`aura_ui::zui_look::icon_name`]).
const ADD: &str = "add";

/// How a desktop's slot of the row shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    /// Its thumbnail, kept at the slot's size
    Thumbnail,
    /// Its thumbnail at another size, scaled into the slot by the scene
    /// ([`super::compose`]): the row leaves the slot empty
    Scaled,
    /// A card with its number, until it has a thumbnail to show
    Placeholder,
}

fn rect(rect: Rectangle) -> Rect {
    Rect::new(rect.x, rect.y, rect.width, rect.height)
}

/// The key of what `spot` names.
pub fn key(spot: Spot) -> Key {
    match spot {
        Spot::Desktop(index) => Key::new("overview/desktop").child(index),
        Spot::New => Key::new("overview/new"),
    }
}

/// The row, faded as far as the overview is open. `shown` says how each
/// desktop's slot shows it, by index; one it doesn't name shows a
/// placeholder. While zoomed the one in front is the live desktop
/// instead.
pub fn row(look: &Look<'_>, row: &Row, shown: &[Shown]) -> Node {
    let mut out = Node::stack().class("overview-row").opacity(look.open);
    for (index, (slot, id)) in row.slots.iter().zip(look.ids).enumerate() {
        if !(look.zoomed() && index == look.front) {
            match shown.get(index).copied().unwrap_or(Shown::Placeholder) {
                Shown::Thumbnail => out = out.child(Node::image(*id).place(rect(*slot))),
                Shown::Scaled => {}
                Shown::Placeholder => out = out.child(placeholder(*slot, index)),
            }
        }
        let under = Rect::new(slot.x, slot.y + slot.height + 2.0, slot.width, row.label);
        out = out.child(
            Node::text((index + 1).to_string())
                .class("overview-number")
                .variant_if("front", index == look.front)
                .place(under),
        );
    }
    let line = line_width(&look.metrics);
    let card = Node::stack()
        .key(key(Spot::New))
        .class("overview-new")
        .place(rect(row.new))
        .hit(Cursor::Pointer)
        .child(Node::icon(ADD).place(icon_square(row.new, line)));
    out = out.child(card);
    // What a click picks: a desktop's thumbnail or the number under it.
    for (index, slot) in row.slots.iter().enumerate() {
        let picked = Rect::new(slot.x, slot.y, slot.width, slot.height + row.label);
        out = out.child(
            Node::stack()
                .key(key(Spot::Desktop(index)))
                .place(picked)
                .hit(Cursor::Pointer),
        );
    }
    out
}

/// A desktop with no thumbnail yet: a card of the page's colour with its
/// number large in the middle.
fn placeholder(slot: Rectangle, index: usize) -> Node {
    Node::stack()
        .class("overview-placeholder")
        .place(rect(slot))
        .child(
            Node::text((index + 1).to_string())
                .class("overview-big-number")
                .fill_width()
                .fill_height(),
        )
}

/// What is drawn over the row: a faint ring round the desktop or the `+`
/// card under the pointer once open, unless it is the desktop in front,
/// and the tab bar's backdrop.
pub fn top(look: &Look<'_>, (row, hover): (&Row, Option<Spot>), width: f32) -> Node {
    let reach = hover_reach(line_width(&look.metrics));
    let mut out = Node::stack();
    let hovered = hover.filter(|_| look.open >= 1.0);
    if let Some(card) = hovered.and_then(|spot| ringed(look, row, spot)) {
        out = out.child(
            Node::stack()
                .class("overview-hover-ring")
                .place(rect(grow(card, reach))),
        );
    }
    let bar = crate::tab_bar::height(&look.metrics);
    out.child(
        Node::stack()
            .class("overview-bar-backdrop")
            .place(Rect::new(0.0, 0.0, width, bar)),
    )
}

/// The card the hover ring goes round with the pointer on `spot`: a
/// desktop's slot, unless it is the one in front, or the `+` card.
fn ringed(look: &Look<'_>, row: &Row, spot: Spot) -> Option<Rectangle> {
    match spot {
        Spot::Desktop(index) => row
            .slots
            .get(index)
            .filter(|_| index != look.front)
            .copied(),
        Spot::New => Some(row.new),
    }
}

/// How far out of a slot the hover ring is drawn, for strokes `line`
/// thick: clear of the thumbnail by a stroke and a bit.
fn hover_reach(line: f32) -> f32 {
    (2.0 * line).max(2.0) + line
}

/// `rect` grown by `by` on every side.
fn grow(rect: Rectangle, by: f32) -> Rectangle {
    Rectangle::new(
        Point::new(rect.x - by, rect.y - by),
        Size::new(rect.width + 2.0 * by, rect.height + 2.0 * by),
    )
}

/// The rectangle `t` of the way from `from` to `to`.
pub fn mix_rect(from: Rectangle, to: Rectangle, t: f32) -> Rectangle {
    let mix = |a: f32, b: f32| a + (b - a) * t;
    Rectangle {
        x: mix(from.x, to.x),
        y: mix(from.y, to.y),
        width: mix(from.width, to.width),
        height: mix(from.height, to.height),
    }
}
