// Cell coordinates become pixel positions.
#![allow(clippy::cast_possible_truncation)]

//! The ATTACHED strip sliding up out of its bottom border as the first
//! attachment comes, and back down behind it as the last one goes.
//!
//! The terminal UI draws the strip, or the chat under it, in the frame
//! the attachment comes or goes in ([`aura_ui_terminal::App::attached_strip`]).
//! While the slide runs, the quads already painted for the frame are
//! moved by whole pixels instead. One value says how far the strip is
//! hidden, 0 in place and 1 slid away, and puts a line between the top
//! of the strip's top row and its bottom border's stroke:
//!
//! - The strip's rows, its top border down to the row over its bottom
//!   border, move down with the line, cut between the line and the
//!   stroke: the strip rises out of its bottom border and sinks back
//!   behind it.
//! - The chat under the strip does not move. It shows above the line,
//!   cut there.
//!
//! A frame draws only one of the two, so the other is the band kept from
//! the last frame that drew it ([`StripBand`]). The bottom row and the
//! upright strokes of the side borders stay where the frame painted
//! them: the strip's sit on the chat panel's.

use super::columns::{row_top, PanelColumns};
use super::{Painter, View};
use crate::geom::{Point, Rectangle};
use crate::scene::Quad;
use crate::shapes;
use ratatui::layout::Rect;

/// Where the strip's rows are painted, in window pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripPlace {
    columns: PanelColumns,
    /// The top of the strip's top border row
    top: i32,
    /// The top of its bottom border row
    bottom: i32,
    /// The top of the bottom border's stroke, where the strip is cut
    stroke: i32,
}

/// The quads painted in the strip's moving rows on one frame: the strip
/// on a frame that drew it, the chat under it on one that did not.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StripBand {
    quads: Vec<Quad>,
}

/// The bands a slide paints with, besides the frame's own.
#[derive(Debug, Clone, Copy, Default)]
pub struct StripBands<'a> {
    /// The strip, kept from the last frame that drew it
    pub strip: Option<&'a StripBand>,
    /// The chat under it, kept from the last frame without it
    pub under: Option<&'a StripBand>,
}

impl StripPlace {
    /// Where `view` paints the strip whose box is `strip`, in cells;
    /// `None` for one with no rows between its borders.
    #[must_use]
    pub fn of(view: &View<'_>, strip: Rect) -> Option<Self> {
        if strip.width < 2 || strip.height < 3 {
            return None;
        }
        let columns = usize::from(strip.x)..usize::from(strip.right());
        let top = |y: u16| row_top(view, strip.x, y);
        let bottom = top(strip.bottom() - 1);
        let cell = Rectangle::new(Point::new(0.0, 0.0), view.metrics.cell);
        let stroke = shapes::horizontal_line('─', cell).map_or(0.0, |(y, _)| y.floor());
        Some(Self {
            columns: PanelColumns::of(view, &columns),
            top: top(strip.y),
            bottom,
            stroke: bottom + stroke as i32,
        })
    }

    /// The quads of `quads` in the strip's moving rows.
    #[must_use]
    pub fn band(&self, quads: &[Quad]) -> StripBand {
        let quads = quads.iter().copied().filter(|&quad| self.moves(quad));
        StripBand {
            quads: quads.collect(),
        }
    }

    /// Move `quads` to the strip `hidden` of the way slid away, 0 to 1.
    /// `shows` says whether they were painted with the strip; the other
    /// of the strip and the chat under it comes from `bands`. Left as
    /// painted when the frame has no strip and no strip was kept.
    pub fn slide(&self, quads: &mut Vec<Quad>, shows: bool, bands: StripBands<'_>, hidden: f32) {
        if !shows && bands.strip.is_none() {
            return;
        }
        let span = (self.stroke - self.top) as f32;
        let line = self.top + (span * hidden.clamp(0.0, 1.0)).round() as i32;
        let lower = line - self.top;
        let strip = |quad: Quad| quad.lowered(lower).clipped(line, self.stroke);
        let under = |quad: Quad| quad.clipped(self.top, line);
        let other = if shows { bands.under } else { bands.strip };
        let extra = other.map_or(0, |band| band.quads.len());
        let mut kept = Vec::with_capacity(quads.len() + extra);
        for quad in quads.drain(..) {
            if !self.moves(quad) {
                kept.push(quad);
            } else if shows {
                kept.extend(strip(quad));
            } else {
                kept.extend(under(quad));
            }
        }
        let others = other.map_or(&[][..], |band| &band.quads[..]);
        for &quad in others {
            kept.extend(if shows { under(quad) } else { strip(quad) });
        }
        *quads = kept;
    }

    /// Whether `quad` moves with the strip's rows: its middle is in them,
    /// and it is not a side border's upright stroke.
    fn moves(&self, quad: Quad) -> bool {
        if quad.w == 0 || quad.h == 0 || !self.columns.holds_middle(quad) {
            return false;
        }
        let cy = quad.y.saturating_add_unsigned(quad.h / 2);
        (self.top..self.bottom).contains(&cy) && !self.columns.is_border_stroke(quad)
    }
}

impl Painter {
    /// The band of the scene last painted, in the rows of `place`.
    #[must_use]
    pub fn strip_band(&self, place: &StripPlace) -> StripBand {
        place.band(&self.scene.quads)
    }

    /// Slide the strip of the scene last painted, for `place`, `hidden`
    /// of the way away ([`StripPlace::slide`]).
    pub fn slide_strip(
        &mut self,
        place: &StripPlace,
        shows: bool,
        bands: StripBands<'_>,
        hidden: f32,
    ) {
        place.slide(&mut self.scene.quads, shows, bands, hidden);
    }
}

#[cfg(test)]
#[path = "strip_slide_tests.rs"]
mod tests;
