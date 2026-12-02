//! Attachments as the native chat shows them under a sent message: a
//! file as a card with its icon, name and size; an image as a rounded
//! placeholder of its thumbnail's size, until thumbnails are decoded
//! (phase 6 of `docs/desktop-native-chat.md`).
//!
//! The input box's chips are drawn with the same look (phase 9).

use super::block::Pen;
use super::hits::{Spot, SpotKind};
use super::layout::{ElementId, LayoutKey};
use super::look::{plain, SANS};
use crate::geom::{Point, Rectangle, Size};
use crate::scene::{Fill, Motion};
use crate::scene::{Layers, Quad};
use crate::text::{Bitmap, Pixels, ShapeKey};
use aura_ui::events::UploadState;
use aura_ui::icon::Icon;
use aura_ui_terminal::view::chat::AttachmentItem;

/// A thumbnail's box, in grid rows tall and as wide as it is tall times
/// this.
const THUMB_ROWS: f32 = 6.0;
const THUMB_ASPECT: f32 = 4.0 / 3.0;
/// A file card's width, in cells.
const CARD_CELLS: f32 = 28.0;

/// The size of what `item` is shown as.
pub fn size_of(item: &AttachmentItem, pen: &Pen<'_>) -> Size {
    let space = pen.space;
    if item.has_thumbnail() {
        let height = (space.cell_h * THUMB_ROWS).round();
        Size::new((height * THUMB_ASPECT).round(), height)
    } else {
        let width = (space.cell_w * CARD_CELLS).min(pen.width).round();
        Size::new(width, (space.cell_h * 2.0).round())
    }
}

/// Paint `items` from `y`, side by side as long as they fit, noting
/// each one's spot; returns the height they took.
pub fn paint(
    pen: &mut Pen<'_>,
    items: &[AttachmentItem],
    (y, out, spots): (f32, &mut Layers, &mut Vec<Spot>),
) -> f32 {
    let gap = pen.space.cell_w.round();
    let top = y + pen.space.line / 2.0;
    let (mut x, mut row_top, mut row_height) = (0.0_f32, top, 0.0_f32);
    for item in items {
        let size = size_of(item, pen);
        if x > 0.0 && x + size.width > pen.width {
            x = 0.0;
            row_top += row_height + gap;
            row_height = 0.0;
        }
        let rect = Rectangle::new(Point::new(pen.left + x, row_top), size);
        spots.push(Spot {
            rect: [rect.x, rect.y, rect.x + rect.width, rect.y + rect.height],
            kind: SpotKind::Attachment { index: item.index },
        });
        if item.has_thumbnail() {
            thumbnail(pen, item, rect, out);
        } else {
            card(pen, item, rect, out);
        }
        x += size.width + gap;
        row_height = row_height.max(size.height);
    }
    row_top + row_height - y
}

/// An image's thumbnail in `rect`, fitted and centered, or its
/// placeholder until it is decoded.
fn thumbnail(pen: &mut Pen<'_>, item: &AttachmentItem, rect: Rectangle, out: &mut Layers) {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let size = (rect.width as u32, rect.height as u32);
    let thumb = (item.preview.as_ref()).and_then(|bytes| pen.thumbs.get(&item.key, bytes, size));
    let Some(thumb) = thumb else {
        placeholder(pen, rect, out);
        return;
    };
    let (x1, y1) = (rect.x + rect.width, rect.y + rect.height);
    let fill = Quad::solid(rect.x, rect.y, x1, y1, pen.colors.card);
    out.under.extend(fill.map(|quad| quad.rounded(6)));
    let id = crate::text::hash_of(&item.key);
    out.over.extend(image_quad(pen.text, id, &thumb, rect));
}

/// The quad that draws `thumb`, image `id`, centered in `rect`, from
/// the atlas.
pub(super) fn image_quad(
    text: &mut crate::text::TextSystem,
    id: u64,
    thumb: &super::thumbs::Thumb,
    rect: Rectangle,
) -> Option<Quad> {
    #[allow(clippy::cast_possible_truncation)]
    let key = ShapeKey {
        shape: THUMB_SHAPE | (id as u32 & !THUMB_SHAPE),
        width: thumb.width,
        height: thumb.height,
        phase: [0, 0],
    };
    let slot = text.atlas_mut().shape(key, || {
        Some(Bitmap {
            dx: 0,
            dy: 0,
            width: thumb.width,
            height: thumb.height,
            pixels: Pixels::Rgba(thumb.rgba.to_vec()),
        })
    });
    let slot = slot?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    let (x, y) = (
        (rect.x + (rect.width - thumb.width as f32) / 2.0).round() as i32,
        (rect.y + (rect.height - thumb.height as f32) / 2.0).round() as i32,
    );
    Some(Quad {
        x,
        y,
        w: slot.w,
        h: slot.h,
        color: [255; 4],
        fill: Fill::Image,
        u: slot.u,
        v: slot.v,
        radius: 0,
        motion: Motion::Still,
    })
}

/// The bit that keeps thumbnails' atlas keys apart from drawn shapes',
/// which are keyed by a character.
const THUMB_SHAPE: u32 = 1 << 31;

/// Where a thumbnail goes, before its pixels are there.
fn placeholder(pen: &mut Pen<'_>, rect: Rectangle, out: &mut Layers) {
    let fill = Quad::solid(
        rect.x,
        rect.y,
        rect.x + rect.width,
        rect.y + rect.height,
        pen.colors.card,
    );
    out.under.extend(fill.map(|quad| quad.rounded(6)));
    let size = (pen.space.cell_h * 1.5).round();
    crate::shapes::icon::icon_in(
        &mut out.over,
        pen.text.atlas_mut(),
        Icon::Image,
        rect,
        size,
        pen.colors.muted,
    );
}

/// A file's card: its icon, its name and its size.
fn card(pen: &mut Pen<'_>, item: &AttachmentItem, rect: Rectangle, out: &mut Layers) {
    let fill = Quad::solid(
        rect.x,
        rect.y,
        rect.x + rect.width,
        rect.y + rect.height,
        pen.colors.card,
    );
    out.under.extend(fill.map(|quad| quad.rounded(6)));
    let side = rect.height;
    let icon = Rectangle::new(Point::new(rect.x, rect.y), Size::new(side, side));
    let size = (pen.space.cell_h * 0.9).round();
    crate::shapes::icon::icon_in(
        &mut out.over,
        pen.text.atlas_mut(),
        Icon::File,
        icon,
        size,
        pen.colors.muted,
    );
    let label = match item.chip() {
        Some(chip) => format!("{chip} {} \u{b7} {}", item.name, item.size()),
        None => format!("{} \u{b7} {}", item.name, item.size()),
    };
    let state = item.state_word().map(|word| format!(" \u{b7} {word}"));
    let state_color = match item.state {
        UploadState::Failed(_) => pen.colors.error,
        _ => pen.colors.muted,
    };
    let mut spans = vec![plain(&label, SANS, pen.colors.text)];
    spans.extend(state.as_deref().map(|word| plain(word, SANS, state_color)));
    let metrics = pen.space.prose(f32::INFINITY);
    let element = ElementId {
        block: item_key(item),
        content: crate::text::hash_of(&(item.bytes, &state)),
        bytes: label.len(),
        element: item.index,
        part: 0,
    };
    let layout = pen
        .layouts
        .layout(LayoutKey::new(element, metrics, 1), || spans.to_vec());
    let text_y = rect.y + ((rect.height - layout.height) / 2.0).round();
    pen.text
        .write_rich(&mut out.over, &layout, Point::new(rect.x + side, text_y));
}

/// A key for an attachment's label, from what tells it apart.
fn item_key(item: &AttachmentItem) -> u64 {
    crate::text::hash_of(&item.key)
}
