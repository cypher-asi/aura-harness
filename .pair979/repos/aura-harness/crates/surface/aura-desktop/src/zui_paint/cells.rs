//! The window's cell pen: what the cell brush (`paint::brush`) draws on
//! the terminal's grid that a zui display list has no item for. Text set
//! on a row's baseline, as the grid's glyphs sit (a display list's text
//! is centred down its box), and tagged as a held shimmer; the box-drawing
//! characters and a popup card's corners, drawn as shapes; and the
//! spinner and aura glyphs the frame animates, held as a stand-in quad.
//!
//! The brush decides what goes where; its boxes (backgrounds, code
//! chips, underlines, the cursor and the buttons) are display list items
//! painted by [`super::paint`]. Only the pen writes quads.

use crate::geom::{Point, Rectangle};
use crate::scene::{CellPx, GlyphKind, Motion, Quad};
use crate::shapes;
use crate::text::{Label, TextSystem};

/// A held shimmer a run of glyphs is part of: the index of its first
/// glyph and the shimmer's length, its ink and its highlight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shimmer {
    pub index: u16,
    pub len: u16,
    pub base: [u8; 4],
    pub hi: [u8; 4],
}

/// Write `label` at `at` into `out`, its glyphs marked as `shimmer` when
/// it is part of one.
pub fn write(
    text: &mut TextSystem,
    out: &mut Vec<Quad>,
    (label, at): (&Label<'_>, Point),
    shimmer: Option<Shimmer>,
) {
    let start = out.len();
    text.write(out, label, at);
    if let Some(shimmer) = shimmer {
        let written = out.get_mut(start..).unwrap_or_default();
        tag_shimmer(written, label.text, shimmer);
    }
}

/// Mark the glyphs of `text` as one shimmer. A space has no quad.
fn tag_shimmer(quads: &mut [Quad], text: &str, shimmer: Shimmer) {
    let mut n = 0;
    for (i, ch) in text.chars().enumerate() {
        if ch.is_whitespace() {
            continue;
        }
        let Some(quad) = quads.get_mut(n) else {
            break;
        };
        quad.motion = Motion::Shimmer {
            index: shimmer
                .index
                .saturating_add(u16::try_from(i).unwrap_or(u16::MAX)),
            len: shimmer.len,
            base: shimmer.base,
            hi: shimmer.hi,
        };
        n += 1;
    }
}

/// Draw `c` across the cell `area` as a built-in shape in `ink`, a popup
/// card's corner first filling its cell cut to its curve when `ground`
/// is its fill. Whether `c` is one of the shapes.
pub fn shape(
    (text, out): (&mut TextSystem, &mut Vec<Quad>),
    c: char,
    area: Rectangle,
    (ink, ground): ([u8; 4], Option<[u8; 4]>),
) -> bool {
    let atlas = text.atlas_mut();
    if let Some(ground) = ground {
        shapes::popup_corner_fill(out, atlas, c, area, ground);
    }
    shapes::draw(out, atlas, c, area, ink)
}

/// A cell-sized stand-in for the animated glyph `kind` over `area`,
/// invisible until the frame stamps the current frame into it. The ink
/// is kept on the motion.
pub fn held(out: &mut Vec<Quad>, area: Rectangle, color: [u8; 4], kind: GlyphKind) {
    let quad = Quad::solid(
        area.x,
        area.y,
        area.x + area.width,
        area.y + area.height,
        [color[0], color[1], color[2], 255],
    );
    if let Some(mut quad) = quad {
        quad.color = [0, 0, 0, 0];
        quad.motion = Motion::Glyph {
            kind,
            cell: CellPx::of(area),
            color,
            clip: None,
        };
        out.push(quad);
    }
}
