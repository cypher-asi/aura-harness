use super::*;
use crate::geom::Rectangle;
use crate::scene::Motion;
use crate::shapes;
use crate::text::{Face, Shaping, TextSystem};

const BLACK: [u8; 4] = [0, 0, 0, 255];
const WHITE: [u8; 4] = [255; 4];

fn pixel(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * width + x) * 4) as usize;
    [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
}

#[test]
fn quads_are_painted_in_order_and_cut_at_the_edges() {
    let text = TextSystem::new();
    let mut scene = Scene::default();
    scene.begin(8, 6, [10, 20, 30, 255]);
    scene
        .quads
        .extend(Quad::solid(-4.0, -4.0, 3.0, 2.0, [200, 0, 0, 255]));
    scene
        .quads
        .extend(Quad::solid(2.0, 1.0, 20.0, 20.0, [0, 0, 255, 128]));
    let mut pixels = Vec::new();
    paint(&scene, text.atlas(), &mut pixels);
    assert_eq!(pixels.len(), 8 * 6 * 4);
    assert_eq!(pixel(&pixels, 8, 0, 0), [200, 0, 0, 255]);
    assert_eq!(pixel(&pixels, 8, 3, 0), [10, 20, 30, 255], "untouched");
    assert_eq!(pixel(&pixels, 8, 2, 1), [100, 0, 128, 255], "half over");
    assert_eq!(pixel(&pixels, 8, 7, 5), [5, 10, 143, 255]);

    // The same list paints the same picture into a used buffer.
    let again = pixels.clone();
    paint(&scene, text.atlas(), &mut pixels);
    assert_eq!(pixels, again);
}

#[test]
fn masks_tint_by_coverage_and_text_lands_on_its_line() {
    let mut text = TextSystem::new();
    let mut scene = Scene::default();
    scene.begin(40, 20, BLACK);
    let cell = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 8.4,
        height: 18.0,
    };
    let atlas = text.atlas_mut();
    assert!(shapes::draw(&mut scene.quads, atlas, '◆', cell, WHITE));
    let run = text.shape("l", Face::mono(false), 14.0, 18.0, Shaping::Basic);
    let glyph = run.glyphs[0].physical((20.0, 0.0), 1.0);
    let slot = text.glyph(glyph.cache_key).expect("`l` has pixels");
    #[allow(clippy::cast_possible_truncation)]
    let baseline = run.baseline.round() as i32;
    scene.quads.push(Quad {
        x: glyph.x + slot.dx,
        y: glyph.y + slot.dy + baseline,
        w: slot.w,
        h: slot.h,
        color: [0, 255, 0, 255],
        fill: Fill::Mask,
        u: slot.u,
        v: slot.v,
        radius: 0,
        motion: Motion::Still,
    });
    let mut pixels = Vec::new();
    paint(&scene, text.atlas(), &mut pixels);

    assert_eq!(pixel(&pixels, 40, 4, 9), WHITE, "inside the diamond");
    assert_eq!(pixel(&pixels, 40, 0, 0), BLACK, "outside it");
    let edge = pixel(&pixels, 40, 1, 8);
    assert!(edge[0] > 0 && edge[0] < 255, "its slanted edge: {edge:?}");
    assert_eq!(edge[0], edge[1], "a gray, between the two colors");

    let green: Vec<(u32, u32)> = (0..20)
        .flat_map(|y| (16..40).map(move |x| (x, y)))
        .filter(|(x, y)| pixel(&pixels, 40, *x, *y)[1] > 128)
        .collect();
    assert!(green.len() > 8, "an `l` is a stem: {green:?}");
    let rows = green.iter().map(|(_, y)| *y);
    let (top, bottom) = (rows.clone().min(), rows.max());
    assert!(top >= Some(1) && bottom <= Some(15), "{top:?}..{bottom:?}");
    assert!(green.iter().all(|(x, _)| (20..29).contains(x)), "{green:?}");
    assert!(green
        .iter()
        .all(|(x, y)| pixel(&pixels, 40, *x, *y)[0] == 0));
}

#[test]
fn a_frame_painted_in_bands_is_the_frame_painted_whole() {
    let mut text = TextSystem::new();
    let mut scene = Scene::default();
    scene.begin(50, 300, [10, 20, 30, 255]);
    for (step, top) in (0u8..).zip([0.0, 60.0, 70.0, 140.0, 148.0, 220.0, 290.0]) {
        let color = [200, step * 30, 90, 100 + step * 20];
        scene
            .quads
            .extend(Quad::solid(-5.0, top, 40.0, top + 20.0, color));
    }
    for y in [60.0, 145.0, 223.0] {
        let cell = Rectangle {
            x: 10.0,
            y,
            width: 8.4,
            height: 18.0,
        };
        shapes::draw(&mut scene.quads, text.atlas_mut(), '◆', cell, WHITE);
    }
    let mut banded = Vec::new();
    paint(&scene, text.atlas(), &mut banded);
    let mut whole = vec![0; banded.len()];
    paint_band(&scene, text.atlas(), &mut whole, 0);
    assert_eq!(banded.len(), 50 * 300 * 4);
    assert!(banded == whole, "the bands meet without a seam");
}

#[test]
fn a_rounded_fill_keeps_its_center_and_gives_up_its_corner() {
    let mut scene = Scene::default();
    scene.begin(28, 28, [0, 0, 0, 255]);
    scene
        .quads
        .extend(Quad::solid(4.0, 4.0, 24.0, 24.0, [0, 200, 0, 255]).map(|quad| quad.rounded(6)));
    let mut pixels = Vec::new();
    let text = TextSystem::new();
    paint(&scene, text.atlas(), &mut pixels);
    assert_eq!(pixel(&pixels, 28, 14, 14)[1], 200, "the middle is the fill");
    assert_eq!(
        pixel(&pixels, 28, 4, 4),
        [0, 0, 0, 255],
        "the corner is outside"
    );
    let edge = pixel(&pixels, 28, 5, 5);
    assert!(edge[1] > 0 && edge[1] < 200, "the curve fades: {edge:?}");
}

#[test]
fn the_png_holds_the_pixels() {
    let rgba = [255, 0, 0, 255, 0, 255, 0, 255];
    let file = png(2, 1, &rgba);
    assert_eq!(&file[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&file[12..16], b"IHDR");
    assert_eq!(&file[16..24], &[0, 0, 0, 2, 0, 0, 0, 1]);
    let data = file.windows(8).position(|w| w == rgba).expect("stored");
    assert_eq!(file[data - 1], 0, "the row's filter byte");
    assert_eq!(&file[file.len() - 8..file.len() - 4], b"IEND");
    assert_eq!(crc32(b"IEND"), 0xae42_6082);
}
