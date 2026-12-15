//! A frame's quads painted on the CPU: what the tests compare, and what
//! the window shows when there is no GPU.
//!
//! One blend per quad pixel, the same the GPU does: the quad's color (or
//! the atlas's, for color glyphs) over what is there, by the color's
//! alpha times the atlas's coverage. The sum is rounded once, at the
//! end, as the GPU rounds what it worked out in floating point.
//!
//! A tall frame is cut into bands of rows, each painted by a thread of
//! its own with every quad cut to the band.
//!
//! Quads in one of the scene's zooms are painted scaled ([`zoom`]), as
//! the shader paints them.

mod zoom;

use crate::scene::{Fill, Quad, Scene};
use crate::text::Atlas;
use std::num::NonZeroUsize;
use std::ops::Range;

/// Rows a thread is given at least: fewer cost more to hand out than to
/// paint.
const BAND_ROWS: usize = 64;
/// Most threads a frame is painted by.
const MOST_BANDS: usize = 8;

/// Paint `scene` into `out` as RGBA rows, top to bottom, resizing it to
/// the scene.
pub fn paint(scene: &Scene, atlas: &Atlas, out: &mut Vec<u8>) {
    let (width, height) = (scene.width as usize, scene.height as usize);
    let stride = width * 4;
    out.clear();
    out.resize(stride * height, 0);
    if stride == 0 {
        return;
    }
    let rows = height.div_ceil(bands(height));
    if rows >= height {
        paint_band(scene, atlas, out, 0);
        return;
    }
    std::thread::scope(|scope| {
        for (index, band) in out.chunks_mut(rows * stride).enumerate() {
            scope.spawn(move || paint_band(scene, atlas, band, index * rows));
        }
    });
}

/// How many bands, a thread each, a frame `height` rows tall is cut into.
pub fn bands(height: usize) -> usize {
    let threads = std::thread::available_parallelism().map_or(1, NonZeroUsize::get);
    threads.min(MOST_BANDS).min(height / BAND_ROWS).max(1)
}

/// Paint the rows of `scene` from row `top` into `band`, as many as it
/// holds.
fn paint_band(scene: &Scene, atlas: &Atlas, band: &mut [u8], top: usize) {
    let [red, green, blue, _] = scene.background;
    for pixel in band.as_chunks_mut::<4>().0 {
        pixel.copy_from_slice(&[red, green, blue, 255]);
    }
    let rows = band.len() / (scene.width as usize * 4);
    let zooms = scene
        .zooms
        .map(|zoom| zoom.map(|zoom| (zoom, zoom.transform())));
    for (index, quad) in scene.quads.iter().enumerate() {
        let zoomed = zooms.iter().flatten().find(|(zoom, _)| zoom.holds(index));
        match zoomed {
            Some((_, transform)) => {
                zoom::paint_quad(quad, transform, (scene, atlas), band, top..top + rows);
            }
            None => paint_quad(quad, scene, atlas, band, top..top + rows),
        }
    }
}

/// Paint `quad` into `out`, which holds the frame's `rows`.
fn paint_quad(quad: &Quad, scene: &Scene, atlas: &Atlas, out: &mut [u8], rows: Range<usize>) {
    let Some(clip) = Clip::new(quad, scene, &rows) else {
        return;
    };
    let stride = scene.width as usize * 4;
    for y in clip.top..clip.bottom {
        let row = clip.row(out, stride, rows.start, y);
        if quad.fill == Fill::Solid && quad.radius == 0 {
            paint_solid(row, quad.color);
        } else if quad.fill == Fill::Solid {
            paint_round(row, quad, y, clip.left);
        } else {
            clip.paint_texels(row, quad, texels_of(quad, scene, atlas), y);
        }
    }
}

/// The part of a quad inside the frame, and in the rows being painted.
struct Clip {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]
impl Clip {
    /// `None` when none of `quad` is there.
    #[inline]
    fn new(quad: &Quad, scene: &Scene, rows: &Range<usize>) -> Option<Self> {
        let left = quad.x.max(0);
        let top = quad.y.max(rows.start as i32);
        let right = quad
            .x
            .saturating_add_unsigned(quad.w)
            .min(scene.width as i32);
        let bottom = quad
            .y
            .saturating_add_unsigned(quad.h)
            .min(scene.height as i32)
            .min(rows.end as i32);
        if right <= left || bottom <= top {
            return None;
        }
        Some(Self {
            left,
            top,
            right,
            bottom,
        })
    }

    /// The clipped part of frame row `y` in `out`, which starts at row
    /// `first` and is `stride` bytes a row.
    #[inline]
    fn row<'a>(&self, out: &'a mut [u8], stride: usize, first: usize, y: i32) -> &'a mut [u8] {
        let span = (self.right - self.left) as usize * 4;
        let start = (y as usize - first) * stride + self.left as usize * 4;
        &mut out[start..start + span]
    }

    /// Row `y` of a quad drawn from `source`'s pixels, `(width, height)`
    /// in size, cut to this clip.
    #[inline]
    fn paint_texels(&self, row: &mut [u8], quad: &Quad, source: Texels<'_>, y: i32) {
        let (pixels, (source_width, source_height)) = source;
        let [red, green, blue, alpha] = quad.color;
        // Skipped columns and rows of the quad are skipped in the atlas.
        let v = quad.v + (y - quad.y) as u32;
        let u = quad.u + (self.left - quad.x) as u32;
        if v >= source_height || u + (self.right - self.left) as u32 > source_width {
            return;
        }
        let from = ((v * source_width + u) * 4) as usize;
        let Some(texels) = pixels.get(from..from + row.len()) else {
            return;
        };
        for (pixel, texel) in row
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(texels.as_chunks::<4>().0)
        {
            let coverage = u32::from(texel[3]) * u32::from(alpha);
            if coverage == 0 {
                continue;
            }
            if quad.fill == Fill::Mask {
                blend(pixel, [red, green, blue], coverage);
            } else {
                blend(pixel, [texel[0], texel[1], texel[2]], coverage);
            }
        }
    }
}

/// RGBA pixels and their width and height, which a quad is drawn from.
type Texels<'a> = (&'a [u8], (u32, u32));

/// What `quad` is drawn from: the scene's picture for
/// [`Fill::Picture`] (nothing when it has none), else the atlas.
fn texels_of<'a>(quad: &Quad, scene: &'a Scene, atlas: &'a Atlas) -> Texels<'a> {
    match (quad.fill, scene.picture.as_deref()) {
        (Fill::Picture, Some(picture)) => (&picture.rgba, (picture.width, picture.height)),
        (Fill::Picture, None) => (&[], (0, 0)),
        _ => (atlas.pixels(), atlas.size()),
    }
}

/// One row of a rounded solid, pixel `y` of the frame, the row starting
/// at column `left`. The corner fades over about one pixel, as the shader
/// does.
fn paint_round(row: &mut [u8], quad: &Quad, y: i32, left: i32) {
    for (index, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = left + i32::try_from(index).unwrap_or(i32::MAX);
        let cover = round_cover(quad, x, y);
        if cover == 0 {
            continue;
        }
        let [red, green, blue, alpha] = quad.color;
        let strength = cover * u32::from(alpha) / 255;
        if strength >= OPAQUE {
            pixel[..3].copy_from_slice(&[red, green, blue]);
        } else {
            blend(pixel, [red, green, blue], strength);
        }
    }
}

/// How much of pixel (`x`, `y`) is inside `quad` when its corners are
/// rounded, [`OPAQUE`] when the pixel is inside. A square quad is opaque.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
fn round_cover(quad: &Quad, x: i32, y: i32) -> u32 {
    let radius = f32::from(quad.radius);
    if radius <= 0.0 {
        return OPAQUE;
    }
    let (w, h) = (quad.w as f32, quad.h as f32);
    let r = radius.min(w * 0.5).min(h * 0.5);
    let local_x = (x - quad.x) as f32 + 0.5;
    let local_y = (y - quad.y) as f32 + 0.5;
    let (half_w, half_h) = (w * 0.5, h * 0.5);
    let qx = (local_x - half_w).abs() - (half_w - r);
    let qy = (local_y - half_h).abs() - (half_h - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let inside = qx.max(qy).min(0.0);
    let cover = (0.5 - (outside + inside - r)).clamp(0.0, 1.0);
    (cover * OPAQUE as f32).round() as u32
}

/// One row of a solid quad in `color`.
#[inline]
fn paint_solid(row: &mut [u8], [red, green, blue, alpha]: [u8; 4]) {
    if alpha == 255 {
        for pixel in row.as_chunks_mut::<4>().0 {
            pixel[..3].copy_from_slice(&[red, green, blue]);
        }
    } else {
        for pixel in row.as_chunks_mut::<4>().0 {
            blend(pixel, [red, green, blue], u32::from(alpha) * 255);
        }
    }
}

/// The product of two alphas that are each 255 when opaque.
const OPAQUE: u32 = 255 * 255;

/// `color` over `pixel`, `alpha` of [`OPAQUE`] strong.
#[allow(clippy::cast_possible_truncation)] // a mix of two bytes is a byte
fn blend(pixel: &mut [u8], color: [u8; 3], alpha: u32) {
    for (under, over) in pixel.iter_mut().zip(color) {
        let mix = u32::from(over) * alpha + u32::from(*under) * (OPAQUE - alpha);
        *under = ((mix + OPAQUE / 2) / OPAQUE) as u8;
    }
}

/// An RGBA image as a PNG file, stored without compressing.
#[cfg(test)]
pub fn png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(rgba.len() + height as usize);
    for row in rgba.chunks(width as usize * 4) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut zlib = vec![0x78, 0x01];
    let blocks: Vec<_> = raw.chunks(0xffff).collect();
    for (i, block) in blocks.iter().enumerate() {
        let len = u16::try_from(block.len()).unwrap_or(u16::MAX);
        zlib.push(u8::from(i + 1 == blocks.len()));
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &raw {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);

    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(*b"IHDR", header), (*b"IDAT", zlib), (*b"IEND", Vec::new())] {
        let len = u32::try_from(data.len()).unwrap_or(u32::MAX);
        out.extend_from_slice(&len.to_be_bytes());
        let start = out.len();
        out.extend_from_slice(&kind);
        out.extend_from_slice(&data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    out
}

#[cfg(test)]
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[cfg(test)]
mod tests;
