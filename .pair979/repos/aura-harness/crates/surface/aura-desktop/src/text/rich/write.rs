//! A laid out paragraph as quads.

use super::RichLayout;
use crate::geom::Point;
use crate::scene::{Fill, Motion, Quad};
use crate::text::TextSystem;

impl TextSystem {
    /// The glyphs of `layout` as quads, its top left at `at`, each in its
    /// span's color.
    #[allow(clippy::cast_possible_truncation)]
    pub fn write_rich(&mut self, out: &mut Vec<Quad>, layout: &RichLayout, at: Point) {
        for line in &layout.lines {
            let top = at.y + line.top;
            let baseline = (line.baseline - line.top).round() as i32;
            for glyph in layout.line_glyphs(line) {
                let color = layout
                    .spans
                    .get(glyph.metadata)
                    .map_or([255; 4], |span| span.color);
                if color[3] == 0 {
                    continue;
                }
                let placed = glyph.physical((at.x, top), 1.0);
                let Some(slot) = self.glyph(placed.cache_key) else {
                    continue;
                };
                out.push(Quad {
                    x: placed.x + slot.dx,
                    y: placed.y + slot.dy + baseline,
                    w: slot.w,
                    h: slot.h,
                    color,
                    fill: if slot.image { Fill::Image } else { Fill::Mask },
                    u: slot.u,
                    v: slot.v,
                    radius: 0,
                    motion: Motion::Still,
                });
            }
        }
    }
}
