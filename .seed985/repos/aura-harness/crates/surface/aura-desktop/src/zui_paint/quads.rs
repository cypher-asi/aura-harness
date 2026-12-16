//! Boxes and icons for the window's pieces that place their own quads by
//! the pixel (the native chat, the cursor, a notice): each is a display
//! list item, painted by [`super::painter`], given as the corners and the
//! RGBA bytes those pieces work in.

use super::painter::{boxes, shapes, Canvas, NoImages};
use crate::geom::Rectangle;
use crate::scene::Quad;
use crate::text::TextSystem;
use aura_ui::icon::Icon;
use aura_ui::zui_look::icon_key;
use zui::paint::Item;
use zui::{Color, Rect};

/// The box from `(x0, y0)` to `(x1, y1)` in `color`, its corners rounded
/// to `radius` pixels, as a display list's box. The corners are put on
/// the pixels whose centres they hold first, as a quad's are, so its
/// width cannot round apart from its right edge.
#[must_use]
pub fn rgba_rect(corners: [f32; 4], color: [u8; 4], radius: f32) -> Item {
    let [x0, y0, x1, y1] = corners.map(|edge| (edge + 0.5).floor());
    let [r, g, b, a] = color;
    Item::Rect {
        rect: Rect::new(x0, y0, x1 - x0, y1 - y0),
        fill: Some(Color::rgba(r, g, b, a)),
        border: None,
        radius,
        shadow: None,
    }
}

/// Paint [`rgba_rect`] into `out`.
pub fn rgba_box(out: &mut Vec<Quad>, corners: [f32; 4], color: [u8; 4], radius: f32) {
    boxes(
        std::slice::from_ref(&rgba_rect(corners, color, radius)),
        out,
    );
}

/// The quads [`rgba_box`] paints, for a caller that puts them somewhere
/// other than the end of a layer (under what it painted already).
#[must_use]
pub fn rgba_quads(corners: [f32; 4], color: [u8; 4], radius: f32) -> Vec<Quad> {
    let mut out = Vec::new();
    rgba_box(&mut out, corners, color, radius);
    out
}

/// The square `size` pixels across in the middle of `rect`, on whole
/// pixels: where an icon of that size in that box is drawn.
#[must_use]
pub fn centred_square(rect: Rectangle, size: f32) -> Rect {
    let size = size.round().max(1.0);
    let left = (rect.x + (rect.width - size) / 2.0).round();
    let top = (rect.y + (rect.height - size) / 2.0).round();
    Rect::new(left, top, size, size)
}

/// `icon` in `color`, `size` pixels square in the middle of `rect`, as a
/// display list's icon painted into `out`.
pub fn icon(
    (text, out): (&mut TextSystem, &mut Vec<Quad>),
    icon: Icon,
    (rect, size): (Rectangle, f32),
    color: [u8; 4],
) {
    let [r, g, b, a] = color;
    let item = Item::Icon {
        rect: centred_square(rect, size),
        name: icon_key(icon),
        color: Color::rgba(r, g, b, a),
    };
    let canvas = &mut Canvas {
        text,
        images: &mut NoImages,
        line: 1.0,
    };
    shapes(std::slice::from_ref(&item), canvas, out);
}

/// The one quad [`rgba_box`] paints, corners rounded to `radius` pixels;
/// `None` when the box covers no pixel.
#[must_use]
pub fn rgba_quad(corners: [f32; 4], color: [u8; 4], radius: u8) -> Option<Quad> {
    rgba_quads(corners, color, f32::from(radius)).pop()
}
