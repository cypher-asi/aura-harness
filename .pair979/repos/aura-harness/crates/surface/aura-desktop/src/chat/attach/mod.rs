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

mod picture;
#[cfg(test)]
mod tests;

pub(super) use picture::image_quad;

use super::block::Pen;
use super::hits::{Spot, SpotKind};
use super::layout::{content_of, ChatLayouts, ElementId, LayoutKey};
use super::look::{plain, ChatColors, Spacing, SANS};
use crate::geom::{Point, Rectangle, Size};
use crate::scene::{Layers, Quad};
use crate::text::{RichLayout, RichMetrics, RichSpan};
use crate::zui_paint;
use aura_ui::events::UploadState;
use aura_ui::icon::Icon;
use aura_ui_terminal::view::chat::AttachmentItem;
use std::sync::Arc;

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

/// An image's own shape, shrunk to fit and never enlarged.
fn thumbnail_size(item: &AttachmentItem, pen: &mut Pen<'_>) -> Size {
    let space = pen.space;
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
        let card = (!item.has_thumbnail())
            .then(|| Card::layout(item, pen.layouts, pen.colors, pen.space, pen.width));
        let size = card
            .as_ref()
            .map_or_else(|| thumbnail_size(item, pen), |card| card.size);
        if x > 0.0 && x + size.width > pen.width {
            x = 0.0;
            row_top += row_height + gap;
            row_height = 0.0;
        }
        let rect = Rectangle::new(Point::new(pen.left + x, row_top), size);
        let reach = if let Some(card) = card {
            card.paint(pen, rect, out);
            rect
        } else {
            thumbnail(pen, item, rect, out)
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
    .filter_map(move |(left, top, right, bottom)| {
        zui_paint::rgba_quad([left, top, right, bottom], color, 0)
    })
}

/// The light of an image under the pointer, its spot at `rect` in the
/// window: its border in `muted` over the resting one, under the image,
/// and a veil of the text colour over its pixels.
pub(in crate::chat) fn light_image(rect: [f32; 4], colors: ChatColors, out: &mut Layers) {
    let [x0, y0, x1, y1] = rect;
    let at = Rectangle::new(Point::new(x0, y0), Size::new(x1 - x0, y1 - y0));
    out.under.extend(border(at, colors.muted));
    let [r, g, b, _] = colors.text;
    out.over.extend(zui_paint::rgba_quad(
        [x0, y0, x1, y1],
        [r, g, b, HOVER_ALPHA],
        0,
    ));
}

/// Where a thumbnail goes, before its pixels are there: its border and
/// the image icon, nothing behind them.
fn placeholder(pen: &mut Pen<'_>, rect: Rectangle, out: &mut Layers) {
    out.under.extend(border(rect, pen.colors.faint));
    let size = (pen.space.cell_h * 1.5).round().min(rect.height);
    zui_paint::icon(
        (&mut *pen.text, &mut out.over),
        Icon::Image,
        (rect, size),
        pen.colors.muted,
    );
}

/// A measured card. Row placement, painting and pointer hits use the same size.
struct Card {
    size: Size,
    icon_column: f32,
    name: Arc<RichLayout>,
    detail: Arc<RichLayout>,
}

impl Card {
    fn layout(
        item: &AttachmentItem,
        layouts: &mut ChatLayouts,
        colors: ChatColors,
        space: Spacing,
        available: f32,
    ) -> Self {
        let width = (space.cell_w * CARD_CELLS).min(available).floor();
        let pad = space.cell_w.round().min(width / 8.0);
        let icon_column = (space.cell_h + pad * 2.0).min(width / 4.0).round();
        let text_width = (width - icon_column - pad).max(1.0);
        let primary = space.prose(text_width);
        let secondary = RichMetrics {
            size: primary.size * 0.875,
            line_height: primary.line_height * 0.875,
            ..primary
        };
        let block = crate::text::hash_of(&item.key);
        let mut line = |part, metrics, spans: &[RichSpan<'_>]| {
            let element = ElementId {
                block,
                content: content_of(spans),
                bytes: spans.iter().map(|span| span.text.len()).sum(),
                element: item.index,
                part,
            };
            layouts.layout(LayoutKey::new(element, metrics, 0), || spans.to_vec())
        };
        let name = line(0, primary, &[plain(&item.name, SANS, colors.text)]);
        let size = item.size();
        let label = match item.chip() {
            Some(chip) => format!("{chip} · {size}"),
            None => size,
        };
        let state = item.state_word().map(|word| format!(" · {word}"));
        let state_color = match item.state {
            UploadState::Failed(_) => colors.error,
            _ => colors.muted,
        };
        let mut spans = vec![plain(&label, SANS, colors.muted)];
        spans.extend(state.as_deref().map(|word| plain(word, SANS, state_color)));
        let detail = line(1, secondary, &spans);
        let height = (name.height + detail.height + pad * 2.0).max(icon_column);
        Self {
            size: Size::new(width, height.ceil()),
            icon_column,
            name,
            detail,
        }
    }

    fn paint(&self, pen: &mut Pen<'_>, rect: Rectangle, out: &mut Layers) {
        let fill = zui_paint::rgba_quad(corners(rect), pen.colors.card, 0);
        out.under.extend(fill.map(|quad| quad.rounded(6)));
        let icon = Rectangle::new(
            Point::new(rect.x, rect.y),
            Size::new(self.icon_column, rect.height),
        );
        let size = (pen.space.cell_h * 0.9).round().min(self.icon_column);
        zui_paint::icon(
            (&mut *pen.text, &mut out.over),
            Icon::File,
            (icon, size),
            pen.colors.muted,
        );
        let x = rect.x + self.icon_column;
        let y = rect.y + ((rect.height - self.name.height - self.detail.height) / 2.0).round();
        pen.text
            .write_rich(&mut out.over, &self.name, Point::new(x, y));
        pen.text.write_rich(
            &mut out.over,
            &self.detail,
            Point::new(x, y + self.name.height),
        );
    }
}
