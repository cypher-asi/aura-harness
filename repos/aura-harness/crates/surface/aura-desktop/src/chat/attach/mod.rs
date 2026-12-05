//! Attachments as the native chat shows them under a sent message: a
//! file as a card with its icon, name and size; an image as its
//! thumbnail, sized to the image's own shape, with a thin border hugging
//! the pixels drawn and nothing behind them (phase 6 of
//! `docs/desktop-native-chat.md`).
//!
//! An image's box comes from its pixel size, read from the encoded
//! header when the block is laid out ([`Thumbs::dimensions`]), so the
//! block keeps its height when the decoded thumbnail lands. Until then
//! the box shows its border and the image icon. The pointer's spot is
//! the image as drawn, so the hover ([`light_image`]) lies on it too.
//!
//! The input box's chips are drawn with the same look (phase 9).
//!
//! [`Thumbs::dimensions`]: super::thumbs::Thumbs::dimensions

#[cfg(test)]
mod tests;

use super::block::Pen;
use super::hits::{Spot, SpotKind};
use super::layout::{ElementId, LayoutKey};
use super::look::{plain, ChatColors, SANS};
use crate::geom::{Point, Rectangle, Size};
use crate::scene::{Fill, Motion};
use crate::scene::{Layers, Quad};
use crate::text::{Bitmap, Pixels, ShapeKey};
use aura_ui::events::UploadState;
use aura_ui::icon::Icon;
use aura_ui_terminal::view::chat::AttachmentItem;

/// The most a thumbnail takes: this many grid rows tall, and as wide as
/// this many times that height (and the text's width).
const THUMB_ROWS: f32 = 6.0;
const THUMB_WIDEST: f32 = 2.0;
/// The box of an image whose size can't be read, as wide as it is tall
/// times this.
const UNKNOWN_ASPECT: f32 = 4.0 / 3.0;
/// The border around an image, in pixels, just outside its pixels.
pub const BORDER: f32 = 1.0;
/// How opaque the text colour lies over an image under the pointer.
const HOVER_ALPHA: u8 = 26;
/// A file card's width, in cells.
const CARD_CELLS: f32 = 28.0;

/// The size of what `item` is shown as: an image its own shape, shrunk
/// to fit the thumbnail's most and never enlarged; a file its card.
pub fn size_of(item: &AttachmentItem, pen: &mut Pen<'_>) -> Size {
    let space = pen.space;
    if !item.has_thumbnail() {
        let width = (space.cell_w * CARD_CELLS).min(pen.width).round();
        return Size::new(width, (space.cell_h * 2.0).round());
    }
    let tallest = (space.cell_h * THUMB_ROWS).round();
    let widest = (tallest * THUMB_WIDEST).min(pen.width).round();
    let pixels = (item.preview.as_ref()).and_then(|bytes| pen.thumbs.dimensions(&item.key, bytes));
    match pixels {
        Some(pixels) => fit_box(pixels, Size::new(widest, tallest)),
        None => Size::new((tallest * UNKNOWN_ASPECT).round(), tallest),
    }
}

/// An image of `pixels` shrunk to fit `most` with its shape kept, never
/// enlarged, at least a pixel each way, on whole pixels.
#[allow(clippy::cast_precision_loss)]
pub fn fit_box((width, height): (u32, u32), most: Size) -> Size {
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (most.width / width).min(most.height / height).min(1.0);
    Size::new(
        (width * scale).round().max(1.0),
        (height * scale).round().max(1.0),
    )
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
        let reach = if item.has_thumbnail() {
            thumbnail(pen, item, rect, out)
        } else {
            card(pen, item, rect, out);
            rect
        };
        spots.push(Spot {
            rect: corners(reach),
            kind: SpotKind::Attachment { index: item.index },
        });
        x += size.width + gap;
        row_height = row_height.max(size.height);
    }
    row_top + row_height - y
}

/// Left, top, right and bottom of `rect`.
const fn corners(rect: Rectangle) -> [f32; 4] {
    [rect.x, rect.y, rect.x + rect.width, rect.y + rect.height]
}

/// An image's thumbnail in `rect`, fitted and centered, with its border,
/// or its placeholder until it is decoded. Returns where its pixels
/// went, which the pointer reaches.
fn thumbnail(
    pen: &mut Pen<'_>,
    item: &AttachmentItem,
    rect: Rectangle,
    out: &mut Layers,
) -> Rectangle {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let size = (rect.width as u32, rect.height as u32);
    let thumb = (item.preview.as_ref()).and_then(|bytes| pen.thumbs.get(&item.key, bytes, size));
    let id = crate::text::hash_of(&item.key);
    let Some(quad) = thumb.and_then(|thumb| image_quad(pen.text, id, &thumb, rect)) else {
        placeholder(pen, rect, out);
        return rect;
    };
    let drawn = quad_rect(&quad);
    out.over.push(quad);
    out.under.extend(border(drawn, pen.colors.faint));
    drawn
}

/// Where `quad` lies.
#[allow(clippy::cast_precision_loss)]
fn quad_rect(quad: &Quad) -> Rectangle {
    Rectangle::new(
        Point::new(quad.x as f32, quad.y as f32),
        Size::new(quad.w as f32, quad.h as f32),
    )
}

/// A [`BORDER`]-wide frame in `color` just outside `rect`, as four
/// quads that leave its inside empty.
pub(in crate::chat) fn border(rect: Rectangle, color: [u8; 4]) -> impl Iterator<Item = Quad> {
    let [x0, y0, x1, y1] = corners(rect);
    [
        (x0 - BORDER, y0 - BORDER, x1 + BORDER, y0),
        (x0 - BORDER, y1, x1 + BORDER, y1 + BORDER),
        (x0 - BORDER, y0, x0, y1),
        (x1, y0, x1 + BORDER, y1),
    ]
    .into_iter()
    .filter_map(move |(left, top, right, bottom)| Quad::solid(left, top, right, bottom, color))
}

/// The light of an image under the pointer, its spot at `rect` in the
/// window: its border in `muted` over the resting one, under the image,
/// and a veil of the text colour over its pixels.
pub(in crate::chat) fn light_image(rect: [f32; 4], colors: ChatColors, out: &mut Layers) {
    let [x0, y0, x1, y1] = rect;
    let at = Rectangle::new(Point::new(x0, y0), Size::new(x1 - x0, y1 - y0));
    out.under.extend(border(at, colors.muted));
    let [r, g, b, _] = colors.text;
    out.over
        .extend(Quad::solid(x0, y0, x1, y1, [r, g, b, HOVER_ALPHA]));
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

/// Where a thumbnail goes, before its pixels are there: its border and
/// the image icon, nothing behind them.
fn placeholder(pen: &mut Pen<'_>, rect: Rectangle, out: &mut Layers) {
    out.under.extend(border(rect, pen.colors.faint));
    let size = (pen.space.cell_h * 1.5).round().min(rect.height);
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
