//! The overview's node trees: the row (a thumbnail, or a numbered
//! placeholder, per desktop with its number under it, and the `+` card),
//! faded as far as the overview is open; and over it the rings and the
//! tab bar's backdrop, never faded. Every piece is placed where the
//! row's layout ([`Row`]) put it, so a click lands on what is drawn.

use super::compose::Look;
use super::layout::{Row, Spot};
use super::style::ring;
use crate::geom::{Point, Rectangle, Size};
use crate::shapes::icon::line_width;
use crate::zui_paint::icon_square;
use zui::component::Cursor;
use zui::{Key, Node, Rect, State};

/// The name of the `+` card's icon ([`aura_ui::zui_look::icon_name`]).
const ADD: &str = "add";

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

/// The row, faded as far as the overview is open. `thumbed` says which
/// desktops, by id, have a thumbnail to show; while zoomed the one in
/// front is the live desktop instead.
pub fn row(look: &Look<'_>, row: &Row, hover: Option<Spot>, thumbed: &dyn Fn(u64) -> bool) -> Node {
    let mut out = Node::stack().class("overview-row").opacity(look.open);
    for (index, (slot, id)) in row.slots.iter().zip(look.ids).enumerate() {
        if !(look.zoomed() && index == look.front) {
            out = out.child(if thumbed(*id) {
                Node::image(*id).place(rect(*slot))
            } else {
                placeholder(*slot, index)
            });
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
        .state(State::Hover, hover == Some(Spot::New))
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

/// The rings and the tab bar's backdrop: the accent ring round the
/// desktop in front, from the whole area while closed to its slot
/// `anchor` while open, and a faint one round the desktop under the
/// pointer once open.
pub fn top(
    look: &Look<'_>,
    (row, hover): (&Row, Option<Spot>),
    anchor: Option<Rectangle>,
    width: f32,
) -> Node {
    let line = line_width(&look.metrics);
    let reach = ring(line) + line;
    let mut out = Node::stack();
    if let Some(Spot::Desktop(index)) = hover.filter(|_| look.open >= 1.0) {
        if let Some(slot) = row.slots.get(index).filter(|_| index != look.front) {
            out = out.child(
                Node::stack()
                    .class("overview-hover-ring")
                    .place(rect(grow(*slot, reach))),
            );
        }
    }
    if let Some(slot) = anchor {
        let target = grow(slot, reach);
        let at = snap(mix_rect(look.area, target, look.open));
        out = out.child(Node::stack().class("overview-ring").place(rect(at)));
    }
    let bar = crate::tab_bar::height(&look.metrics);
    out.child(
        Node::stack()
            .class("overview-bar-backdrop")
            .place(Rect::new(0.0, 0.0, width, bar)),
    )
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

/// `rect` on whole pixels.
fn snap(rect: Rectangle) -> Rectangle {
    let (left, top) = (rect.x.round(), rect.y.round());
    Rectangle {
        x: left,
        y: top,
        width: (rect.x + rect.width).round() - left,
        height: (rect.y + rect.height).round() - top,
    }
}
