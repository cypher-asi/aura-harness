//! A frame shrunk to a thumbnail, on the CPU, from its quads rather than
//! its pixels: nothing is rasterized at full size.
//!
//! Each quad is blended into the small picture by how much of each of
//! its pixels it covers. A solid quad blends its color; a glyph or drawn
//! shape blends its color by the mean coverage of its atlas pixels, kept
//! per atlas slot, which is what text a few pixels tall looks like; an
//! image is sampled at the middle of each pixel it covers. Rounded
//! corners are left square: at this scale they are under a pixel.

// Quad positions and thumbnail pixels become each other.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use crate::scene::{Fill, Picture, Quad, Scene};
use crate::text::Atlas;
use rustc_hash::FxHashMap;

/// The part of a frame a thumbnail shows, in the frame's pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crop {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// What shrinking keeps between thumbnails: the mean coverage of each
/// atlas slot drawn, and a buffer to blend in.
#[derive(Default)]
pub struct Shrinker {
    /// Mean coverage by the slot's `(u, v, w, h)`, for the atlas's
    /// `generation`
    densities: FxHashMap<(u32, u32, u32, u32), f32>,
    generation: u64,
    blend: Vec<[f32; 3]>,
}

/// How the quads of a frame land on the thumbnail.
struct Mapping {
    crop: Crop,
    size: (u32, u32),
    scale: (f32, f32),
}

impl Shrinker {
    /// `scene`'s `crop` shrunk to `size`, as opaque RGBA rows into `out`,
    /// glyphs and images read from `atlas`.
    pub fn shrink(
        &mut self,
        scene: &Scene,
        atlas: &Atlas,
        crop: Crop,
        size: (u32, u32),
        out: &mut Vec<u8>,
    ) {
        if self.generation != atlas.generation() {
            self.densities.clear();
            self.generation = atlas.generation();
        }
        let (width, height) = size;
        let bg = scene.background;
        let back = [f32::from(bg[0]), f32::from(bg[1]), f32::from(bg[2])];
        self.blend.clear();
        self.blend.resize(width as usize * height as usize, back);
        let map = Mapping {
            crop,
            size,
            scale: (
                width as f32 / crop.width.max(1) as f32,
                height as f32 / crop.height.max(1) as f32,
            ),
        };
        for quad in &scene.quads {
            self.add(quad, (atlas, scene.picture.as_deref()), &map);
        }
        out.clear();
        out.reserve(self.blend.len() * 4);
        for pixel in &self.blend {
            let channel = |value: f32| value.round().clamp(0.0, 255.0) as u8;
            out.extend_from_slice(&[channel(pixel[0]), channel(pixel[1]), channel(pixel[2]), 255]);
        }
    }

    /// Blend `quad` in.
    fn add(&mut self, quad: &Quad, (atlas, picture): (&Atlas, Option<&Picture>), map: &Mapping) {
        let (sx, sy) = map.scale;
        let x0 = (quad.x - map.crop.x) as f32 * sx;
        let y0 = (quad.y - map.crop.y) as f32 * sy;
        let (x1, y1) = (x0 + quad.w as f32 * sx, y0 + quad.h as f32 * sy);
        let (width, height) = (map.size.0 as f32, map.size.1 as f32);
        if x1 <= 0.0 || y1 <= 0.0 || x0 >= width || y0 >= height {
            return;
        }
        let alpha = f32::from(quad.color[3]) / 255.0;
        let rect = [x0, y0, x1, y1];
        match quad.fill {
            Fill::Solid => self.cover(map.size, rect, quad.color, alpha),
            Fill::Mask => {
                let density = self.density(atlas, quad);
                self.cover(map.size, rect, quad.color, alpha * density);
            }
            Fill::Image => self.sample((atlas.pixels(), atlas.size()), quad, map, alpha),
            Fill::Picture => {
                if let Some(picture) = picture {
                    let size = (picture.width, picture.height);
                    self.sample((&picture.rgba, size), quad, map, alpha);
                }
            }
        }
    }

    /// The mean coverage of `quad`'s atlas pixels, worked out once a slot.
    fn density(&mut self, atlas: &Atlas, quad: &Quad) -> f32 {
        let key = (quad.u, quad.v, quad.w, quad.h);
        *self.densities.entry(key).or_insert_with(|| {
            let (aw, ah) = atlas.size();
            let pixels = atlas.pixels();
            let (mut sum, mut count) = (0u64, 0u64);
            for y in quad.v..(quad.v + quad.h).min(ah) {
                for x in quad.u..(quad.u + quad.w).min(aw) {
                    let at = ((y * aw + x) * 4 + 3) as usize;
                    sum += u64::from(pixels.get(at).copied().unwrap_or(0));
                    count += 1;
                }
            }
            if count == 0 {
                0.0
            } else {
                sum as f32 / (count as f32 * 255.0)
            }
        })
    }

    /// Blend `color` at `alpha` over the pixels of the rectangle
    /// `[x0, y0, x1, y1]`, each by how much of it the rectangle covers.
    fn cover(&mut self, (width, height): (u32, u32), rect: [f32; 4], color: [u8; 4], alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        let [x0, y0, x1, y1] = rect;
        let ink = [
            f32::from(color[0]),
            f32::from(color[1]),
            f32::from(color[2]),
        ];
        let columns = span(x0, x1, width);
        for py in span(y0, y1, height) {
            let down = overlap(py, y0, y1);
            let row = py as usize * width as usize;
            for px in columns.clone() {
                let weight = alpha * down * overlap(px, x0, x1);
                let pixel = &mut self.blend[row + px as usize];
                for (channel, value) in pixel.iter_mut().zip(ink) {
                    *channel += (value - *channel) * weight;
                }
            }
        }
    }

    /// Blend an image quad's pixels in, from the atlas or the scene's
    /// picture, `aw` × `ah` RGBA, one read at the middle of each
    /// thumbnail pixel it covers.
    fn sample(
        &mut self,
        (pixels, (aw, ah)): (&[u8], (u32, u32)),
        quad: &Quad,
        map: &Mapping,
        alpha: f32,
    ) {
        let (sx, sy) = map.scale;
        let (width, height) = map.size;
        if aw == 0 || ah == 0 {
            return;
        }
        let left = (quad.x - map.crop.x) as f32;
        let top = (quad.y - map.crop.y) as f32;
        let rect = [
            left * sx,
            top * sy,
            (left + quad.w as f32) * sx,
            (top + quad.h as f32) * sy,
        ];
        for py in span(rect[1], rect[3], height) {
            let ty = ((py as f32 + 0.5) / sy - top).clamp(0.0, quad.h as f32 - 1.0) as u32;
            let down = overlap(py, rect[1], rect[3]);
            for px in span(rect[0], rect[2], width) {
                let tx = ((px as f32 + 0.5) / sx - left).clamp(0.0, quad.w as f32 - 1.0) as u32;
                let (u, v) = ((quad.u + tx).min(aw - 1), (quad.v + ty).min(ah - 1));
                let at = ((v * aw + u) * 4) as usize;
                let Some(texel) = pixels.get(at..at + 4) else {
                    continue;
                };
                let weight =
                    alpha * down * overlap(px, rect[0], rect[2]) * f32::from(texel[3]) / 255.0;
                let pixel = &mut self.blend[py as usize * width as usize + px as usize];
                for (channel, value) in pixel.iter_mut().zip(texel) {
                    *channel += (f32::from(*value) - *channel) * weight;
                }
            }
        }
    }
}

/// The whole pixels from `start` to `end` touches, within `0..most`.
fn span(start: f32, end: f32, most: u32) -> std::ops::Range<u32> {
    let first = start.floor().max(0.0) as u32;
    let last = (end.ceil().max(0.0) as u32).min(most);
    first..last.max(first)
}

/// How much of pixel `at` (from `at` to `at + 1`) lies from `start` to
/// `end`.
fn overlap(at: u32, start: f32, end: f32) -> f32 {
    let at = at as f32;
    (end.min(at + 1.0) - start.max(at)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Motion;
    use crate::text::TextSystem;

    const BG: [u8; 4] = [10, 10, 10, 255];

    fn scene(quads: Vec<Quad>) -> Scene {
        Scene {
            width: 200,
            height: 120,
            background: BG,
            quads,
            picture: None,
            zooms: Default::default(),
        }
    }

    /// The frame under a 20 pixel bar, shrunk ten times.
    fn shrunk(scene: &Scene, text: &TextSystem) -> Vec<u8> {
        let crop = Crop {
            x: 0,
            y: 20,
            width: 200,
            height: 100,
        };
        let mut out = Vec::new();
        Shrinker::default().shrink(scene, text.atlas(), crop, (20, 10), &mut out);
        assert_eq!(out.len(), 20 * 10 * 4);
        out
    }

    fn pixel(out: &[u8], x: usize, y: usize) -> [u8; 4] {
        let at = (y * 20 + x) * 4;
        [out[at], out[at + 1], out[at + 2], out[at + 3]]
    }

    fn quad(fill: Fill, (x, y, w, h): (i32, i32, u32, u32), color: [u8; 4]) -> Quad {
        Quad {
            x,
            y,
            w,
            h,
            color,
            fill,
            u: 0,
            v: 0,
            radius: 0,
            motion: Motion::Still,
        }
    }

    #[test]
    fn a_solid_quad_blends_by_how_much_of_each_pixel_it_covers() {
        let text = TextSystem::new();
        // The left half under the bar, and half a thumbnail pixel more.
        let red = [250, 0, 0, 255];
        let out = shrunk(
            &scene(vec![quad(Fill::Solid, (0, 20, 105, 100), red)]),
            &text,
        );
        assert_eq!(pixel(&out, 0, 0), red);
        assert_eq!(pixel(&out, 9, 9), red);
        assert_eq!(pixel(&out, 10, 5), [130, 5, 5, 255], "half covered");
        assert_eq!(pixel(&out, 11, 5), BG, "untouched");
    }

    #[test]
    fn the_bar_above_the_crop_is_left_out() {
        let text = TextSystem::new();
        let bar = quad(Fill::Solid, (0, 0, 200, 20), [0, 250, 0, 255]);
        let out = shrunk(&scene(vec![bar]), &text);
        assert!(out.chunks(4).all(|p| p == BG), "nothing of the bar");
    }

    #[test]
    fn glyphs_blend_their_color_by_their_mean_coverage() {
        let mut text = TextSystem::new();
        // A mask slot, white at half coverage, ten pixels square.
        let slot = text
            .atlas_mut()
            .image(10, 10, &[255, 255, 255, 128].repeat(100))
            .expect("room");
        let mut glyph = quad(Fill::Mask, (0, 20, 10, 10), [250, 250, 250, 255]);
        (glyph.u, glyph.v) = (slot.u, slot.v);
        let out = shrunk(&scene(vec![glyph]), &text);
        let lit = pixel(&out, 0, 0);
        assert!((125..=132).contains(&lit[0]), "{lit:?}");
    }

    #[test]
    fn images_are_sampled_in_their_own_colors() {
        let mut text = TextSystem::new();
        let mut rgba = Vec::new();
        for _y in 0..20 {
            for x in 0..20 {
                rgba.extend_from_slice(if x < 10 {
                    &[0, 0, 240, 255]
                } else {
                    &[240, 240, 0, 255]
                });
            }
        }
        let slot = text.atlas_mut().image(20, 20, &rgba).expect("room");
        let mut image = quad(Fill::Image, (100, 40, 20, 20), [255; 4]);
        (image.u, image.v) = (slot.u, slot.v);
        let out = shrunk(&scene(vec![image]), &text);
        assert_eq!(pixel(&out, 10, 2), [0, 0, 240, 255]);
        assert_eq!(pixel(&out, 11, 3), [240, 240, 0, 255]);
    }
}
