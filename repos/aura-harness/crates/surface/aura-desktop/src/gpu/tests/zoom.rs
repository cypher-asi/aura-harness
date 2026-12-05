//! Zoomed quads on the GPU, against the CPU's.

use super::{drawn_characters, picture_quads, same_within, solid_quads, text_quads, Offscreen};
use crate::geom::{Point, Rectangle, Size};
use crate::scene::{Quad, Scene, Zoom};
use crate::text::TextSystem;

/// Channel levels a zoomed frame may be apart: both average texels in
/// floating point, in another order.
const ZOOMED_CLOSE: u8 = 2;

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
    Rectangle::new(Point::new(x, y), Size::new(width, height))
}

/// A frame of everything the GPU draws, laid out 300 × 160, behind a
/// background quad of its own.
fn everything(text: &mut TextSystem, scene: &mut Scene) {
    scene.begin(300, 160, [10, 20, 30, 255]);
    let quads = &mut scene.quads;
    quads.extend(Quad::solid(0.0, 0.0, 300.0, 160.0, [40, 44, 52, 255]));
    solid_quads(quads);
    text_quads(text, quads, [255, 255, 255, 255]);
    drawn_characters(text, quads);
    picture_quads(text, quads);
    quads.extend(Quad::solid(150.0, 90.0, 210.0, 140.0, [0, 200, 90, 200]).map(|q| q.rounded(9)));
}

#[test]
#[ignore = "needs a graphics adapter: cargo test -p aura-desktop -- --ignored gpu"]
fn the_gpu_paints_zoomed_quads_as_the_cpu_does() {
    let mut gpu = Offscreen::new().expect("a graphics adapter");
    let mut text = TextSystem::new();
    let mut scene = Scene::default();
    let whole = rect(0.0, 0.0, 300.0, 160.0);
    let cases = [
        (
            "shrunk to under a third",
            rect(20.25, 30.5, 91.0, 48.5),
            whole,
        ),
        ("shrunk a little", rect(10.0, 6.0, 240.0, 128.0), whole),
        (
            "grown and clipped",
            rect(-60.0, -20.0, 450.0, 240.0),
            rect(10.0, 10.0, 280.0, 140.0),
        ),
        (
            "not scaled, moved",
            rect(7.0, 5.0, 300.0, 160.0),
            rect(0.0, 0.0, 200.0, 160.0),
        ),
    ];
    for (what, to, clip) in cases {
        everything(&mut text, &mut scene);
        let count = scene.quads.len();
        scene.zooms[0] = Some(Zoom::new(0..count, whole, to, clip));
        same_within(&mut gpu, &scene, text.atlas_mut(), what, ZOOMED_CLOSE);
    }
}

#[test]
#[ignore = "needs a graphics adapter: cargo test -p aura-desktop -- --ignored gpu"]
fn the_gpu_paints_two_zooms_over_unzoomed_quads_as_the_cpu_does() {
    let mut gpu = Offscreen::new().expect("a graphics adapter");
    let mut text = TextSystem::new();
    let mut scene = Scene::default();
    let whole = rect(0.0, 0.0, 300.0, 160.0);
    everything(&mut text, &mut scene);
    let count = scene.quads.len();
    scene.zooms[0] = Some(Zoom::new(
        0..count / 2,
        whole,
        rect(0.0, 0.0, 150.0, 80.0),
        whole,
    ));
    scene.zooms[1] = Some(Zoom::new(
        count / 2..count,
        whole,
        rect(150.0, 80.0, 150.0, 80.0),
        whole,
    ));
    scene
        .quads
        .extend(Quad::solid(0.0, 70.0, 300.0, 74.0, [255, 0, 0, 255]));
    same_within(
        &mut gpu,
        &scene,
        text.atlas_mut(),
        "two zooms",
        ZOOMED_CLOSE,
    );
    scene.zooms[1] = Some(Zoom::new(
        count / 2..count,
        whole,
        whole,
        rect(400.0, 0.0, 10.0, 10.0),
    ));
    same_within(
        &mut gpu,
        &scene,
        text.atlas_mut(),
        "a zoom cut away",
        ZOOMED_CLOSE,
    );
}
