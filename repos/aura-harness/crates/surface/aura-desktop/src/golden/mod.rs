//! Pixel goldens: a piece of the window drawn from fixed models, metrics
//! and clocks by the CPU rasterizer, checked against a PNG kept beside
//! this file. They pin how a piece looks while the code drawing it
//! changes (the zui migration, `repos/zui/docs/design.md` §7): recorded
//! on the code before, they must still pass on the code after.
//!
//! A channel may be off by [`CLOSE`] levels, for blend rounding, and no
//! more. `AURA_DESKTOP_BLESS=1` writes the goldens anew. A failing check
//! writes the picture drawn and a diff (the differing pixels in red) to
//! `target/golden-diff/`.

use crate::scene::{Layers, Picture, Scene};
use crate::text::TextSystem;
use std::path::PathBuf;
use std::sync::Arc;

/// Channel levels a pixel may be off the golden by.
const CLOSE: u8 = 2;

/// What a golden is drawn on: its size and page colour.
#[derive(Debug, Clone, Copy)]
pub struct Page {
    pub width: u32,
    pub height: u32,
    pub background: [u8; 4],
}

/// Draw `layers` on `page`, its `under` quads before its `over` ones, with
/// `picture` for any picture quad, and check it against golden `name`.
pub fn check_layers(
    name: &str,
    page: Page,
    layers: &Layers,
    picture: Option<Arc<Picture>>,
    text: &TextSystem,
) {
    let mut scene = Scene::default();
    scene.begin(page.width, page.height, page.background);
    scene.quads.extend_from_slice(&layers.under);
    scene.quads.extend_from_slice(&layers.over);
    scene.picture = picture;
    check_scene(name, &scene, text);
}

/// Draw `scene` and check it against golden `name`.
pub fn check_scene(name: &str, scene: &Scene, text: &TextSystem) {
    let mut pixels = Vec::new();
    crate::raster::paint(scene, text.atlas(), &mut pixels);
    check_pixels(name, (scene.width, scene.height), &pixels);
}

/// Check the part `[left, top, right, bottom]` of `pixels`, a page
/// `size` RGBA, against golden `name`: a piece of a whole window, whose
/// rest (a clock, the other panes) no golden of the piece holds. The
/// part is cut to the page.
pub fn check_crop(name: &str, (width, height): (u32, u32), pixels: &[u8], part: [u32; 4]) {
    let [left, top, right, bottom] = part;
    let (right, bottom) = (right.min(width), bottom.min(height));
    let (left, top) = (left.min(right), top.min(bottom));
    let row_bytes = width as usize * 4;
    let mut out = Vec::with_capacity((right - left) as usize * (bottom - top) as usize * 4);
    for y in top..bottom {
        let start = y as usize * row_bytes;
        out.extend_from_slice(&pixels[start + left as usize * 4..start + right as usize * 4]);
    }
    check_pixels(name, (right - left, bottom - top), &out);
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/golden")
}

fn encode(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let image = image::RgbaImage::from_raw(width, height, pixels.to_vec())
        .unwrap_or_else(|| panic!("{width}x{height} pixels"));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap_or_else(|error| panic!("encoding a golden: {error}"));
    bytes.into_inner()
}

/// Check `pixels`, `size` RGBA, against golden `name`, or write it when
/// blessing.
pub fn check_pixels(name: &str, (width, height): (u32, u32), pixels: &[u8]) {
    let path = dir().join(format!("{name}.png"));
    if std::env::var_os("AURA_DESKTOP_BLESS").is_some() {
        std::fs::write(&path, encode(width, height, pixels))
            .unwrap_or_else(|error| panic!("writing {}: {error}", path.display()));
        return;
    }
    let bytes = std::fs::read(&path).unwrap_or_else(|error| {
        panic!(
            "golden {} is missing ({error}): run with AURA_DESKTOP_BLESS=1",
            path.display()
        )
    });
    let golden = image::load_from_memory(&bytes)
        .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()))
        .to_rgba8();
    assert_eq!(
        (golden.width(), golden.height()),
        (width, height),
        "{name}: drawn at another size than its golden"
    );
    let off = differing(golden.as_raw(), pixels);
    if off.is_empty() {
        return;
    }
    let diff = diff_image(pixels, &off);
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/golden-diff");
    let _ = std::fs::create_dir_all(&out);
    let _ = std::fs::write(
        out.join(format!("{name}.png")),
        encode(width, height, pixels),
    );
    let _ = std::fs::write(
        out.join(format!("{name}.diff.png")),
        encode(width, height, &diff),
    );
    let first = off[0];
    let (x, y) = (first % width as usize, first / width as usize);
    panic!(
        "{name}: {} pixels differ from the golden, the first at ({x}, {y}); \
         the picture and its diff are in {}",
        off.len(),
        out.display()
    );
}

/// The pixels of `drawn` more than [`CLOSE`] off `golden` in a channel.
fn differing(golden: &[u8], drawn: &[u8]) -> Vec<usize> {
    golden
        .chunks(4)
        .zip(drawn.chunks(4))
        .enumerate()
        .filter(|(_, (a, b))| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > CLOSE))
        .map(|(index, _)| index)
        .collect()
}

/// `drawn` dimmed, the pixels at `off` red.
fn diff_image(drawn: &[u8], off: &[usize]) -> Vec<u8> {
    let mut out: Vec<u8> = drawn
        .chunks(4)
        .flat_map(|p| [p[0] / 3, p[1] / 3, p[2] / 3, 255])
        .collect();
    for index in off {
        out[index * 4..index * 4 + 4].copy_from_slice(&[255, 0, 0, 255]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_off_by_more_than_the_rounding_are_found() {
        let golden = [10, 10, 10, 255, 10, 10, 10, 255];
        let drawn = [12, 8, 10, 255, 13, 10, 10, 255];
        assert_eq!(differing(&golden, &drawn), [1]);
    }
}
