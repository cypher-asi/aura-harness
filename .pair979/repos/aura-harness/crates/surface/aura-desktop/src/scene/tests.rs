use super::*;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;

const RED: [u8; 4] = [255, 0, 0, 255];

fn row(text: &str) -> Vec<Cell> {
    let mut buffer = Buffer::empty(Rect::new(0, 0, 12, 1));
    buffer.set_string(0, 0, text, Style::default());
    buffer.content
}

fn mark(x: u8) -> Quad {
    let x = f32::from(x);
    Quad::solid(x, 0.0, x + 1.0, 1.0, RED).expect("a pixel")
}

#[test]
fn solid_quads_cover_the_pixels_whose_centers_are_inside() {
    let quad = Quad::solid(1.4, 2.5, 3.6, 4.49, RED).expect("covers pixels");
    assert_eq!((quad.x, quad.y, quad.w, quad.h), (1, 3, 3, 1));
    assert!(Quad::solid(1.6, 0.0, 2.4, 1.0, RED).is_none(), "no center");
    assert!(Quad::solid(0.0, 0.0, 4.0, 4.0, [1, 2, 3, 0]).is_none());
    assert_eq!(quad.lowered(18).y, 21);

    let mut layers = Layers::default();
    layers.over.push(quad);
    let mut frame = Layers::default();
    frame.extend_lowered(&layers, 10);
    assert_eq!((frame.under.len(), frame.over[0].y), (0, 13));
}

#[test]
fn clipping_keeps_the_atlas_pixels_under_what_is_left() {
    let glyph = Quad {
        fill: Fill::Mask,
        u: 40,
        v: 100,
        ..Quad::solid(0.0, 10.0, 4.0, 20.0, RED).expect("a quad")
    };
    let top = glyph.clipped(14, 30).expect("its lower part");
    assert_eq!((top.y, top.h, top.u, top.v), (14, 6, 40, 104));
    let bottom = glyph.clipped(0, 12).expect("its upper part");
    assert_eq!((bottom.y, bottom.h, bottom.v), (10, 2, 100));
    assert_eq!(glyph.clipped(20, 40), None);

    let solid = Quad::solid(0.0, 10.0, 4.0, 20.0, RED).expect("a quad");
    assert_eq!(
        solid.clipped(15, 30).map(|q| (q.y, q.h, q.v)),
        Some((15, 5, 0))
    );

    let mut layers = Layers::default();
    layers.under.push(solid);
    layers.over.push(glyph);
    let mut frame = Layers::default();
    frame.extend_clipped(&layers, -8, 4..10);
    assert_eq!(frame.under.len(), 1);
    assert_eq!(
        (frame.over[0].y, frame.over[0].h, frame.over[0].v),
        (4, 6, 102)
    );
}

#[test]
fn a_row_is_built_once_for_what_it_holds() {
    let mut cache = RowCache::default();
    let (a, b) = (row("hello"), row("world"));
    let mut builds = 0;
    for cells in [&a, &b, &a, &a] {
        let quads = cache.row(0, cells, None, (&[], &[]), |out| {
            builds += 1;
            out.under.push(mark(7));
        });
        assert_eq!(quads.under, [mark(7)]);
        assert!(quads.over.is_empty());
    }
    assert_eq!(builds, 2);
    assert_eq!(cache.finish_frame(), 2);

    cache.row(0, &a, None, (&[], &[]), |_| {
        panic!("kept from the last frame")
    });
    assert_eq!(cache.finish_frame(), 0);

    let mut built = false;
    cache.row(4, &a, None, (&[], &[]), |_| built = true);
    assert!(built, "the same cells further along are other quads");
}

#[test]
fn only_the_content_runs_inside_a_piece_count() {
    let mut cache = RowCache::default();
    let cells = row("hello");
    let (inside, outside) = (2..5, 12..30);
    cache.row(0, &cells, None, (&[], &[]), |_| {});
    cache.row(
        0,
        &cells,
        None,
        (std::slice::from_ref(&outside), &[]),
        |_| panic!("a run in another piece of the row"),
    );
    let mut built = false;
    cache.row(0, &cells, None, (&[inside.clone(), outside], &[]), |_| {
        built = true;
    });
    assert!(built, "a run inside the piece is drawn in another face");
    cache.row(0, &cells, None, (&[inside], &[]), |_| {
        panic!("the same run inside the piece")
    });
}

#[test]
fn rows_not_drawn_for_longest_are_forgotten() {
    let mut cache = RowCache::new(8);
    for frame in 0..40 {
        cache.row(0, &row(&format!("row {frame}")), None, (&[], &[]), |_| {});
        cache.row(0, &row("always"), None, (&[], &[]), |_| {});
        cache.finish_frame();
    }
    assert!(cache.len() <= 8, "{} rows kept", cache.len());
    cache.row(0, &row("always"), None, (&[], &[]), |_| {
        panic!("drawn every frame")
    });
    cache.row(0, &row("row 39"), None, (&[], &[]), |_| {
        panic!("drawn last frame")
    });
    let mut rebuilt = false;
    cache.row(0, &row("row 0"), None, (&[], &[]), |_| rebuilt = true);
    assert!(rebuilt, "the oldest row was dropped");
}

#[test]
fn clearing_forgets_every_row() {
    let mut cache = RowCache::default();
    cache.row(0, &row("hello"), None, (&[], &[]), |_| {});
    cache.clear();
    let mut rebuilt = false;
    cache.row(0, &row("hello"), None, (&[], &[]), |_| rebuilt = true);
    assert!(rebuilt);
}
