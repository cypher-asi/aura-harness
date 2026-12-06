//! Inline code in the native chat's prose, on a box of the code box's
//! gray (`design::inline_code`). The box reaches
//! [`theme::inline_code_box`] past the code: a few pixels above its
//! capitals and below its baseline, its descenders inside the bottom
//! room, and a little past each side. Message lines are tall enough
//! ([`theme::chat_line`]) that boxes on two adjacent lines never touch.
//!
//! The box is drawn a line at a time, one per run of boxed glyphs, so
//! two stretches of code on a line get two boxes and code that wraps
//! gets one on each line. Spaces at a run's ends are left out of it, so
//! the space a wrapped line ends with has none.

use super::block::Cursor;
use crate::geom::Point;
use crate::text::{RichLayout, RichLine};
use crate::theme;
use crate::zui_paint;

/// Corner radius of an inline code box, in pixels.
const CODE_RADIUS: u8 = 3;

impl Cursor<'_, '_> {
    /// The boxes behind the inline code of `layout`, written at `at`.
    pub(super) fn inline_code_boxes(&mut self, layout: &RichLayout, at: Point) {
        if !layout.spans.iter().any(|span| span.boxed) {
            return;
        }
        let (above, below, side) = theme::inline_code_box(self.pen.metrics.font_size);
        for line in &layout.lines {
            let baseline = at.y + line.baseline;
            let (top, bottom) = ((baseline - above).round(), (baseline + below).round());
            for (left, right) in boxed_runs(layout, line) {
                let (x0, x1) = ((at.x + left - side).round(), (at.x + right + side).round());
                let shade = zui_paint::rgba_quad(
                    [x0, top, x1, bottom],
                    self.pen.colors.surface,
                    CODE_RADIUS,
                );
                self.out.under.extend(shade);
            }
        }
    }
}

/// The left and right edges, from the line's start, of each run of
/// boxed glyphs on `line` of `layout`, without the spaces at its ends.
pub(super) fn boxed_runs(layout: &RichLayout, line: &RichLine) -> Vec<(f32, f32)> {
    let mut runs = Vec::new();
    let mut run: Option<(f32, f32)> = None;
    for glyph in layout.line_glyphs(line) {
        let boxed = (layout.spans.get(glyph.metadata)).is_some_and(|span| span.boxed);
        if !boxed {
            runs.extend(run.take());
            continue;
        }
        let blank =
            (layout.text.get(glyph.start..glyph.end)).is_none_or(|text| text.trim().is_empty());
        if blank {
            continue;
        }
        let (left, right) = run.get_or_insert((glyph.x, glyph.x + glyph.w));
        *left = left.min(glyph.x);
        *right = right.max(glyph.x + glyph.w);
    }
    runs.extend(run);
    runs
}
