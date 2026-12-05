//! The bytes the shader reads: quads, the frame uniform, and the runs
//! of quads that go up.

use super::super::frame::{changed_runs, encode, frame_uniform};
use super::super::{FRAME_BYTES, INSTANCE};
use crate::scene::{Fill, Motion, Quad};

#[test]
fn a_quad_is_encoded_as_the_shader_reads_it() {
    let quad = Quad {
        x: -3,
        y: 7,
        w: 20,
        h: 18,
        color: [1, 2, 3, 4],
        fill: Fill::Mask,
        u: 512,
        v: 96,
        radius: 0,
        motion: Motion::Still,
    };
    let mut bytes = Vec::new();
    encode(&mut bytes, &quad);
    encode(&mut bytes, &quad.lowered(1));
    assert_eq!(bytes.len(), 2 * INSTANCE);
    let word =
        |at: usize| u32::from_ne_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    assert_eq!(word(0), (-3i32).cast_unsigned());
    assert_eq!([word(4), word(8), word(12)], [7, 20, 18]);
    assert_eq!([word(16), word(20)], [512, 96]);
    assert_eq!(&bytes[24..28], &[1, 2, 3, 4]);
    assert_eq!(word(28), 1);
    assert_eq!(word(INSTANCE + 4), 8, "the next quad, one row lower");
}

#[test]
fn only_the_quads_that_changed_go_up() {
    let at = |quad: usize| quad * INSTANCE;
    let frame = |quads: usize, changed: &[usize]| -> Vec<u8> {
        (0..quads)
            .flat_map(|quad| [u8::from(changed.contains(&quad)); INSTANCE])
            .collect()
    };
    let last = frame(100, &[]);
    let mut runs = Vec::new();
    changed_runs(&last, &last, &mut runs);
    assert!(runs.is_empty(), "a frame like the last uploads nothing");

    changed_runs(&last, &frame(100, &[3, 5, 60]), &mut runs);
    assert_eq!(
        runs,
        [at(3)..at(6), at(60)..at(61)],
        "changes close together go up as one"
    );
    changed_runs(&last, &frame(104, &[60]), &mut runs);
    assert_eq!(
        runs,
        [at(60)..at(61), at(100)..at(104)],
        "and quads past the last frame's"
    );

    let everywhere: Vec<usize> = (0..1000).step_by(20).collect();
    changed_runs(&frame(1000, &[]), &frame(1000, &everywhere), &mut runs);
    let [run] = runs.as_slice() else {
        panic!("changes all over go up as one: {runs:?}");
    };
    assert_eq!(*run, at(0)..at(981));
}

#[test]
fn the_frame_uniform_holds_the_size_and_each_zoom_as_the_shader_reads_it() {
    use crate::geom::{Point, Rectangle, Size};
    use crate::scene::{Zoom, MOST_ZOOMS};
    let rect = |x: f32, y: f32, w: f32, h: f32| Rectangle::new(Point::new(x, y), Size::new(w, h));
    let zoom = Zoom::new(
        5..9,
        rect(0.0, 40.0, 800.0, 560.0),
        rect(100.0, 80.0, 200.0, 140.0),
        rect(100.0, 80.0, 200.0, 140.0),
    );
    let bytes = frame_uniform((800, 600), &[None, Some(zoom)]);
    assert_eq!(bytes.len(), FRAME_BYTES);
    assert_eq!(FRAME_BYTES, 16 + MOST_ZOOMS * 48, "the shader's struct");
    let word =
        |at: usize| u32::from_ne_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let float = |at: usize| f32::from_bits(word(at));
    assert_eq!([float(0), float(4)], [800.0, 600.0]);
    assert_eq!([word(16), word(20)], [0, 0], "no first zoom: a run of none");
    let second = 16 + 48;
    assert_eq!([word(second), word(second + 4)], [5, 9]);
    assert_eq!([float(second + 8), float(second + 12)], [0.25, 0.25]);
    assert_eq!([float(second + 16), float(second + 20)], [100.0, 70.0]);
    let clip: Vec<f32> = (0..4).map(|i| float(second + 32 + 4 * i)).collect();
    assert_eq!(clip, [100.0, 80.0, 300.0, 220.0]);
}
