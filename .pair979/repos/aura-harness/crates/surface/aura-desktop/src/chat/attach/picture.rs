//! A thumbnail's picture quad: its pixels kept in the atlas and the quad
//! that shows them, as the overview's thumbnails are
//! (`shell/overview/cache.rs`). A picture has no display list item
//! that reads an atlas the chat fills itself.

use crate::geom::Rectangle;
use crate::scene::{Fill, Motion, Quad};
use crate::text::{Bitmap, Pixels, ShapeKey};

/// The quad that draws `thumb`, image `id`, centered in `rect`, from
/// the atlas.
pub(in crate::chat) fn image_quad(
    text: &mut crate::text::TextSystem,
    id: u64,
    thumb: &crate::chat::thumbs::Thumb,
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
