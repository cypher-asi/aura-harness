//! A run of a scene's quads drawn scaled: laid out in one rectangle and
//! drawn into another, cut to a clip. The quads stay as they were laid
//! out, so a frame that only moves the zoom changes no quad; the GPU
//! gets the zoom as a few numbers of its uniform ([`crate::gpu`]), and
//! [`crate::raster`] honors it the same way.
//!
//! A zoomed quad covers each screen pixel by how much of the pixel its
//! scaled rectangle overlaps, so a line thinner than a pixel fades
//! instead of flickering as it shrinks, and its texels are averaged over
//! the pixel's footprint ([`taps`]) rather than read one for one.

// Rectangles in pixels become 256ths and back, and tap counts.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use super::{CellPx, Quad};
use crate::geom::Rectangle;
use std::ops::Range;

/// How many zooms a scene can have.
pub const MOST_ZOOMS: usize = 2;

/// Most texels read along each axis for one pixel of a shrunk quad.
pub const MOST_TAPS: u32 = 4;

/// A run of quads drawn from one rectangle into another. Rectangles are
/// in 256ths of a pixel so the scene stays [`Eq`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Zoom {
    /// The first quad of the run, an index into the scene's list
    pub first: u32,
    /// The quad after the run
    pub end: u32,
    /// The rectangle the quads are laid out in
    pub from: CellPx,
    /// Where that rectangle is drawn
    pub to: CellPx,
    /// The part of the frame the run draws in
    pub clip: CellPx,
}

/// A zoom worked out in pixels: a point `p` of the layout lands at
/// `p * scale + offset`, and nothing is drawn outside `clip`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub scale: [f32; 2],
    pub offset: [f32; 2],
    /// Left, top, right and bottom edges
    pub clip: [f32; 4],
}

/// Where a zoomed quad lands: its whole rectangle on screen, and the
/// part of it inside the clip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Landing {
    /// Left, top, right and bottom of the scaled quad
    pub whole: [f32; 4],
    /// The same cut to the clip, never empty
    pub shown: [f32; 4],
}

impl Zoom {
    /// The quads `quads` of a scene, laid out in `from`, drawn into `to`
    /// and cut to `clip`.
    pub fn new(quads: Range<usize>, from: Rectangle, to: Rectangle, clip: Rectangle) -> Self {
        let index = |at: usize| u32::try_from(at).unwrap_or(u32::MAX);
        Self {
            first: index(quads.start),
            end: index(quads.end),
            from: CellPx::of(from),
            to: CellPx::of(to),
            clip: CellPx::of(clip),
        }
    }

    /// Whether the quad at `index` is in the run.
    pub const fn holds(&self, index: usize) -> bool {
        let index = index as u64;
        self.first as u64 <= index && index < self.end as u64
    }

    /// The zoom in pixels.
    pub fn transform(&self) -> Transform {
        let (from, to, clip) = (self.from.rect(), self.to.rect(), self.clip.rect());
        // A rectangle with no width draws nothing rather than dividing
        // by zero.
        let ratio = |to: f32, from: f32| if from > 0.0 { to / from } else { 0.0 };
        let scale = [ratio(to.width, from.width), ratio(to.height, from.height)];
        Transform {
            scale,
            offset: [to.x - from.x * scale[0], to.y - from.y * scale[1]],
            clip: [clip.x, clip.y, clip.x + clip.width, clip.y + clip.height],
        }
    }
}

impl Transform {
    /// Where `quad` lands, `None` when none of it is inside the clip.
    pub fn land(&self, quad: &Quad) -> Option<Landing> {
        let [sx, sy] = self.scale;
        let [ox, oy] = self.offset;
        let (x0, y0) = (quad.x as f32, quad.y as f32);
        let whole = [
            x0 * sx + ox,
            y0 * sy + oy,
            (x0 + quad.w as f32) * sx + ox,
            (y0 + quad.h as f32) * sy + oy,
        ];
        let [cl, ct, cr, cb] = self.clip;
        let shown = [
            whole[0].max(cl),
            whole[1].max(ct),
            whole[2].min(cr),
            whole[3].min(cb),
        ];
        (shown[2] > shown[0] && shown[3] > shown[1]).then_some(Landing { whole, shown })
    }
}

/// How many texels along an axis are read for a pixel of a quad drawn at
/// `scale`: one when it is not shrunk, else enough to cover the pixel's
/// footprint, at most [`MOST_TAPS`].
pub fn taps(scale: f32) -> u32 {
    if scale >= 1.0 || scale <= 0.0 {
        1
    } else {
        ((1.0 / scale).ceil() as u32).clamp(1, MOST_TAPS)
    }
}

/// How much of the pixel from `at` to `at + 1` the span from `start` to
/// `end` covers, 0 to 1.
pub fn overlap(at: f32, start: f32, end: f32) -> f32 {
    ((at + 1.0).min(end) - at.max(start)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{Point, Size};

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(width, height))
    }

    #[test]
    fn a_zoom_maps_its_rectangle_onto_the_other_and_keeps_its_clip() {
        let zoom = Zoom::new(
            3..7,
            rect(0.0, 40.0, 800.0, 600.0),
            rect(100.0, 140.0, 200.0, 150.0),
            rect(100.0, 140.0, 200.0, 150.0),
        );
        assert!(!zoom.holds(2) && zoom.holds(3) && zoom.holds(6) && !zoom.holds(7));
        let t = zoom.transform();
        assert_eq!(t.scale, [0.25, 0.25]);
        assert_eq!(t.offset, [100.0, 130.0]);
        assert_eq!(t.clip, [100.0, 140.0, 300.0, 290.0]);
        let corner = |x: f32, y: f32| [x * t.scale[0] + t.offset[0], y * t.scale[1] + t.offset[1]];
        assert_eq!(corner(0.0, 40.0), [100.0, 140.0], "from's corner on to's");
        assert_eq!(corner(800.0, 640.0), [300.0, 290.0]);
    }

    #[test]
    fn rectangles_keep_their_fractions_through_256ths() {
        let r = rect(10.25, -3.5, 99.75, 0.125);
        let zoom = Zoom::new(0..1, r, r, r);
        assert_eq!(zoom.from.rect(), r);
        assert_eq!(zoom.transform().scale, [1.0, 1.0]);
        assert_eq!(zoom.transform().offset, [0.0, 0.0]);
    }

    #[test]
    fn a_quad_lands_cut_to_the_clip_or_not_at_all() {
        let zoom = Zoom::new(
            0..1,
            rect(0.0, 0.0, 100.0, 100.0),
            rect(0.0, 0.0, 50.0, 50.0),
            rect(0.0, 0.0, 20.0, 50.0),
        );
        let t = zoom.transform();
        let quad = |x: f32, w: f32| Quad::solid(x, 0.0, x + w, 10.0, [1, 2, 3, 255]);
        let landing = t.land(&quad(10.0, 50.0).expect("a quad")).expect("shown");
        assert_eq!(landing.whole, [5.0, 0.0, 30.0, 5.0]);
        assert_eq!(landing.shown, [5.0, 0.0, 20.0, 5.0]);
        assert_eq!(t.land(&quad(60.0, 10.0).expect("a quad")), None);
    }

    #[test]
    fn shrinking_reads_more_texels_up_to_a_limit() {
        let cases = [(2.0, 1), (1.0, 1), (0.75, 2), (0.5, 2), (0.3, 4), (0.1, 4)];
        for (scale, expected) in cases {
            assert_eq!(taps(scale), expected, "{scale}");
        }
        assert!((overlap(3.0, 3.25, 9.0) - 0.75).abs() < 1e-6);
        assert!((overlap(3.0, 0.0, 3.5) - 0.5).abs() < 1e-6);
        assert!(overlap(3.0, 5.0, 9.0) == 0.0);
    }
}
