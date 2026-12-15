//! A zoomed quad painted on the CPU, as `quad.wgsl` paints it on the
//! GPU: scaled and moved by its zoom, cut to the zoom's clip, each pixel
//! covered by how much of it the scaled quad overlaps, and its texels
//! averaged over the pixel's footprint when shrunk, read between the
//! four nearest when grown.

// Pixel edges become indexes, and levels become bytes.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use super::{blend, texels_of, Texels, OPAQUE};
use crate::scene::{overlap, taps, Fill, Quad, Scene, Transform};
use crate::text::Atlas;
use std::ops::Range;

/// What a zoomed quad's pixels are worked out from.
struct Sampler<'a> {
    quad: &'a Quad,
    /// Left and top of the scaled quad on screen
    start: [f32; 2],
    scale: [f32; 2],
    texels: Texels<'a>,
}

/// Paint `quad`, of the zoom `transform`, into `out`, which holds the
/// frame's `rows`.
pub(super) fn paint_quad(
    quad: &Quad,
    transform: &Transform,
    (scene, atlas): (&Scene, &Atlas),
    out: &mut [u8],
    rows: Range<usize>,
) {
    let Some(landing) = transform.land(quad) else {
        return;
    };
    let [left, top, right, bottom] = landing.shown;
    let span = Span {
        first: left.floor().max(0.0) as usize,
        end: (right.ceil().min(scene.width as f32).max(0.0)) as usize,
        left,
        right,
    };
    let first_y = top.floor().max(rows.start as f32) as usize;
    let end_y = bottom.ceil().min(rows.end as f32).max(0.0) as usize;
    let sampler = Sampler {
        quad,
        start: [landing.whole[0], landing.whole[1]],
        scale: transform.scale,
        texels: texels_of(quad, scene, atlas),
    };
    let stride = scene.width as usize * 4;
    // A square solid is one color: only its edges are partly covered.
    let flat = quad.fill == Fill::Solid && quad.radius == 0;
    for y in first_y..end_y {
        let down = overlap(y as f32, top, bottom);
        let start = (y - rows.start) * stride;
        let Some(row) = out.get_mut(start..start + stride) else {
            continue;
        };
        if flat {
            span.paint_flat(row, quad.color, down);
        } else {
            for x in span.first..span.end {
                let cover = down * overlap(x as f32, left, right);
                let (color, alpha) = sampler.pixel(x, y, cover);
                put(row, x, color, alpha);
            }
        }
    }
}

/// The columns of a row a zoomed quad touches, and its edges.
struct Span {
    first: usize,
    end: usize,
    left: f32,
    right: f32,
}

impl Span {
    /// The quad's part of `row` in `color`, `down` of the row's height
    /// covered: one strength for the columns it covers whole, worked out
    /// pixel by pixel only at its two edges.
    fn paint_flat(&self, row: &mut [u8], color: [u8; 4], down: f32) {
        let [red, green, blue, alpha] = color;
        let (ink, opacity) = ([red, green, blue], f32::from(alpha) / 255.0 * down);
        let inner_first = (self.left.ceil() as usize).clamp(self.first, self.end);
        let inner_end = (self.right.floor() as usize).clamp(inner_first, self.end);
        let edges = (self.first..inner_first).chain(inner_end..self.end);
        for x in edges {
            let cover = overlap(x as f32, self.left, self.right);
            put(row, x, ink, opacity * cover);
        }
        let strength = strength(opacity);
        let Some(inner) = row.get_mut(inner_first * 4..inner_end * 4) else {
            return;
        };
        for pixel in inner.as_chunks_mut::<4>().0 {
            if strength == OPAQUE {
                pixel[..3].copy_from_slice(&ink);
            } else if strength > 0 {
                blend(pixel, ink, strength);
            }
        }
    }
}

/// `alpha`, 0 to 1, as a strength of [`OPAQUE`].
fn strength(alpha: f32) -> u32 {
    ((alpha * OPAQUE as f32).round() as u32).min(OPAQUE)
}

/// `color` over pixel `x` of `row`, `alpha` strong.
fn put(row: &mut [u8], x: usize, color: [u8; 3], alpha: f32) {
    let strength = strength(alpha);
    match row.get_mut(x * 4..x * 4 + 3) {
        Some(pixel) if strength == OPAQUE => pixel.copy_from_slice(&color),
        Some(pixel) if strength > 0 => blend(pixel, color, strength),
        _ => {}
    }
}

impl Sampler<'_> {
    /// The color of pixel (`x`, `y`) and how strongly it goes over what
    /// is there, 0 to 1, the quad covering `cover` of the pixel.
    fn pixel(&self, x: usize, y: usize, cover: f32) -> ([u8; 3], f32) {
        let quad = self.quad;
        let [red, green, blue, alpha] = quad.color;
        let ink = [red, green, blue];
        let opacity = f32::from(alpha) / 255.0;
        let local = [
            (x as f32 + 0.5 - self.start[0]) / self.scale[0],
            (y as f32 + 0.5 - self.start[1]) / self.scale[1],
        ];
        if quad.fill == Fill::Solid {
            let rounded = if quad.radius == 0 {
                1.0
            } else {
                let dist = round_distance(local, [quad.w as f32, quad.h as f32], quad.radius);
                let scale = self.scale[0].min(self.scale[1]);
                (0.5 - dist * scale).clamp(0.0, 1.0)
            };
            return (ink, opacity * cover.min(rounded));
        }
        let [r, g, b, a] = self.filtered(local);
        let strength = opacity * a * cover;
        if quad.fill == Fill::Mask {
            (ink, strength)
        } else {
            let level = |value: f32| (value * 255.0).round().clamp(0.0, 255.0) as u8;
            ([level(r), level(g), level(b)], strength)
        }
    }

    /// The texels under the pixel at `local` in the quad, not
    /// premultiplied, 0 to 1.
    fn filtered(&self, local: [f32; 2]) -> [f32; 4] {
        let quad = self.quad;
        let texel = [quad.u as f32 + local[0], quad.v as f32 + local[1]];
        let [sx, sy] = self.scale;
        let sum = if sx >= 1.0 && sy >= 1.0 {
            self.bilinear(texel)
        } else {
            self.mean(texel)
        };
        if sum[3] <= 0.0 {
            return [0.0; 4];
        }
        [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3], sum[3]]
    }

    /// Premultiplied, between the four texels nearest `texel`.
    fn bilinear(&self, texel: [f32; 2]) -> [f32; 4] {
        let (tx, ty) = (texel[0] - 0.5, texel[1] - 0.5);
        let (bx, by) = (tx.floor(), ty.floor());
        let (fx, fy) = (tx - bx, ty - by);
        let at = |dx: f32, dy: f32| self.fetch(bx + dx, by + dy);
        let top = mix(at(0.0, 0.0), at(1.0, 0.0), fx);
        let bottom = mix(at(0.0, 1.0), at(1.0, 1.0), fx);
        mix(top, bottom, fy)
    }

    /// Premultiplied, the mean of a grid of texels over the footprint of
    /// the pixel whose middle is at `texel`.
    fn mean(&self, texel: [f32; 2]) -> [f32; 4] {
        let [sx, sy] = self.scale;
        let (nx, ny) = (taps(sx), taps(sy));
        let mut sum = [0.0; 4];
        for j in 0..ny {
            let along_y = (j as f32 + 0.5) / ny as f32 - 0.5;
            for i in 0..nx {
                let along_x = (i as f32 + 0.5) / nx as f32 - 0.5;
                let x = (texel[0] + along_x / sx).floor();
                let y = (texel[1] + along_y / sy).floor();
                let tap = self.fetch(x, y);
                for (total, value) in sum.iter_mut().zip(tap) {
                    *total += value;
                }
            }
        }
        let count = (nx * ny) as f32;
        sum.map(|total| total / count)
    }

    /// The texel at (`x`, `y`), kept inside the quad's own, premultiplied.
    fn fetch(&self, x: f32, y: f32) -> [f32; 4] {
        let quad = self.quad;
        let last_x = (quad.u + quad.w.saturating_sub(1)) as f32;
        let last_y = (quad.v + quad.h.saturating_sub(1)) as f32;
        let x = x.clamp(quad.u as f32, last_x) as usize;
        let y = y.clamp(quad.v as f32, last_y) as usize;
        let (pixels, (width, _)) = self.texels;
        let at = (y * width as usize + x) * 4;
        let Some(texel) = pixels.get(at..at + 4) else {
            return [0.0; 4];
        };
        let a = f32::from(texel[3]) / 255.0;
        let channel = |index: usize| f32::from(texel[index]) / 255.0 * a;
        [channel(0), channel(1), channel(2), a]
    }
}

fn mix(from: [f32; 4], to: [f32; 4], t: f32) -> [f32; 4] {
    std::array::from_fn(|index| from[index] + (to[index] - from[index]) * t)
}

/// How far `local` is outside a rectangle of `extent` with corners
/// rounded to `radius`, negative inside: the shader's `round_distance`.
fn round_distance(local: [f32; 2], extent: [f32; 2], radius: u8) -> f32 {
    let half = [extent[0] * 0.5, extent[1] * 0.5];
    let r = f32::from(radius).min(half[0]).min(half[1]);
    let qx = (local[0] - half[0]).abs() - (half[0] - r);
    let qy = (local[1] - half[1]).abs() - (half[1] - r);
    let outside = qx.max(0.0).hypot(qy.max(0.0));
    outside + qx.max(qy).min(0.0) - r
}

#[cfg(test)]
mod tests {
    use super::super::{paint, paint_band};
    use crate::geom::{Point, Rectangle, Size};
    use crate::scene::{Fill, Motion, Quad, Scene, Zoom};
    use crate::text::{Bitmap, Pixels, ShapeKey, TextSystem};

    const BACK: [u8; 4] = [0, 0, 0, 255];

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(width, height))
    }

    fn red_at(pixels: &[u8], width: u32, x: u32, y: u32) -> u8 {
        pixels[((y * width + x) * 4) as usize]
    }

    /// A 40 × 40 frame of one red quad, zoomed from the whole frame into
    /// `to` and cut to `clip`.
    fn zoomed_solid(quad: (f32, f32, f32, f32), to: Rectangle, clip: Rectangle) -> Vec<u8> {
        let mut scene = Scene::default();
        scene.begin(40, 40, BACK);
        let (x0, y0, x1, y1) = quad;
        scene
            .quads
            .extend(Quad::solid(x0, y0, x1, y1, [255, 0, 0, 255]));
        scene.zooms[0] = Some(Zoom::new(0..1, rect(0.0, 0.0, 40.0, 40.0), to, clip));
        let mut pixels = Vec::new();
        paint(&scene, TextSystem::new().atlas(), &mut pixels);
        pixels
    }

    #[test]
    fn a_solid_zoomed_by_half_lands_with_its_edges_partly_covered() {
        let whole = rect(0.0, 0.0, 40.0, 40.0);
        let pixels = zoomed_solid((4.0, 4.0, 13.0, 13.0), rect(0.0, 0.0, 20.0, 20.0), whole);
        // It lands from 2 to 6.5.
        assert_eq!(red_at(&pixels, 40, 1, 3), 0, "left of it");
        assert_eq!(red_at(&pixels, 40, 2, 3), 255);
        assert_eq!(red_at(&pixels, 40, 5, 5), 255);
        assert_eq!(red_at(&pixels, 40, 6, 3), 128, "half the last column");
        assert_eq!(red_at(&pixels, 40, 6, 6), 64, "a quarter of the corner");
        assert_eq!(red_at(&pixels, 40, 7, 3), 0);
    }

    #[test]
    fn the_clip_cuts_a_zoomed_quad_and_one_outside_paints_nothing() {
        let to = rect(0.0, 0.0, 20.0, 20.0);
        let pixels = zoomed_solid((4.0, 4.0, 13.0, 13.0), to, rect(0.0, 0.0, 4.0, 40.0));
        assert_eq!(red_at(&pixels, 40, 3, 3), 255);
        assert_eq!(red_at(&pixels, 40, 4, 3), 0, "past the clip");
        let none = zoomed_solid((4.0, 4.0, 13.0, 13.0), to, rect(30.0, 30.0, 10.0, 10.0));
        assert!(none.as_chunks::<4>().0.iter().all(|p| *p == BACK));
    }

    #[test]
    fn a_checker_mask_zoomed_by_half_averages_to_half_coverage() {
        let mut text = TextSystem::new();
        let checker: Vec<u8> = (0..16 * 16)
            .flat_map(|at| {
                let on = (at % 16 + at / 16) % 2 == 0;
                [255, 255, 255, if on { 255 } else { 0 }]
            })
            .collect();
        let key = ShapeKey {
            shape: 77_000,
            width: 16,
            height: 16,
            phase: [0, 0],
        };
        let bitmap = Bitmap {
            dx: 0,
            dy: 0,
            width: 16,
            height: 16,
            pixels: Pixels::Rgba(checker),
        };
        let slot = text.atlas_mut().shape(key, || Some(bitmap)).expect("room");
        let mut scene = Scene::default();
        scene.begin(16, 16, BACK);
        scene.quads.push(Quad {
            x: 0,
            y: 0,
            w: slot.w,
            h: slot.h,
            color: [255, 255, 255, 255],
            fill: Fill::Mask,
            u: slot.u,
            v: slot.v,
            radius: 0,
            motion: Motion::Still,
        });
        let whole = rect(0.0, 0.0, 16.0, 16.0);
        scene.zooms[0] = Some(Zoom::new(0..1, whole, rect(0.0, 0.0, 8.0, 8.0), whole));
        let mut pixels = Vec::new();
        paint(&scene, text.atlas(), &mut pixels);
        for (x, y) in [(0, 0), (3, 4), (7, 7)] {
            assert_eq!(red_at(&pixels, 16, x, y), 128, "({x}, {y}) is gray");
        }
        assert_eq!(red_at(&pixels, 16, 8, 8), 0, "outside it");
    }

    #[test]
    fn a_zoomed_frame_painted_in_bands_is_the_frame_painted_whole() {
        let text = TextSystem::new();
        let mut scene = Scene::default();
        scene.begin(50, 300, [10, 20, 30, 255]);
        for (step, top) in (0u8..).zip([0.0, 60.0, 70.0, 140.0, 148.0, 220.0, 290.0]) {
            let color = [200, step * 30, 90, 100 + step * 20];
            let quad = Quad::solid(-5.0, top, 40.0, top + 20.0, color);
            scene.quads.extend(quad.map(|quad| quad.rounded(step)));
        }
        let from = rect(0.0, 0.0, 50.0, 300.0);
        scene.zooms[0] = Some(Zoom::new(1..5, from, rect(3.5, 20.25, 31.0, 186.0), from));
        let mut banded = Vec::new();
        paint(&scene, text.atlas(), &mut banded);
        let mut whole = vec![0; banded.len()];
        paint_band(&scene, text.atlas(), &mut whole, 0);
        assert!(banded == whole, "the bands meet without a seam");
    }
}
