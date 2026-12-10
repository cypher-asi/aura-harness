use super::*;
use crate::scene::{Fill, Quad};

const RED: [u8; 4] = [255, 0, 0, 255];

#[test]
fn a_quad_is_cut_to_the_clip_and_its_atlas_pixels_move_with_it() {
    let solid = Quad {
        x: 10,
        y: 20,
        w: 30,
        h: 10,
        color: RED,
        fill: Fill::Solid,
        u: 0,
        v: 0,
        radius: 0,
        motion: crate::scene::Motion::Still,
    };
    let part = clipped(&solid, [15, 0, 100, 25]).expect("overlaps");
    assert_eq!((part.x, part.y, part.w, part.h), (15, 20, 25, 5));
    assert_eq!((part.u, part.v), (0, 0));
    assert!(
        clipped(&solid, [40, 0, 100, 100]).is_none(),
        "touching only"
    );

    let glyph = Quad {
        fill: Fill::Mask,
        u: 100,
        v: 200,
        ..solid
    };
    let part = clipped(&glyph, [12, 23, 30, 100]).expect("overlaps");
    assert_eq!((part.x, part.y, part.w, part.h), (12, 23, 18, 7));
    assert_eq!((part.u, part.v), (102, 203));
}

#[test]
fn text_that_does_not_fit_is_cut_short() {
    assert_eq!(fit("sonnet", 6), "sonnet");
    assert_eq!(fit("task coder · write greet()", 10), "task code…");
    assert_eq!(fit("日本語", 4), "日…");
    assert_eq!(fit("abc", 0), "");
}

/// The pixels of canvas cell (2, 1) at zoom 1, as the pen snaps them.
fn cell_2_1(metrics: Metrics) -> crate::geom::Rectangle {
    let snap = |size: f32| (size * 2.0).round() / 2.0;
    crate::geom::Rectangle::new(
        Point::new(
            (2.0 * metrics.cell.width).round(),
            metrics.cell.height.round(),
        ),
        crate::geom::Size::new(snap(metrics.cell.width), snap(metrics.cell.height)),
    )
}

/// The quads `draw` draws over the canvas with a pen at zoom 1, in red.
fn drawn_by(draw: impl FnOnce(&mut CanvasPen, Color)) -> Vec<Quad> {
    let mut out = Layers::default();
    crate::text::with(|text| {
        let at = Placement {
            area: Rect::new(0, 0, 40, 10),
            origin: Point::new(0.0, 0.0),
            pan: (0.0, 0.0),
            zoom: 1.0,
            bg: Color::from_rgb8(0, 0, 0),
        };
        let red = Color::from_rgb8(RED[0], RED[1], RED[2]);
        draw(
            &mut CanvasPen::new(text, Metrics::new(14.0), &mut out, at),
            red,
        );
    });
    out.over
}

/// The quads `mark` draws for `c` in canvas cell (2, 1) at zoom 1.
fn marked(c: char) -> Vec<Quad> {
    drawn_by(|pen, red| pen.mark(c, (2.0, 1.0), red))
}

/// The quads the window's own shape for `c` is drawn with in canvas
/// cell (2, 1) at zoom 1, if it has one.
fn shape_of(c: char) -> Option<Vec<Quad>> {
    let mut shaped = Vec::new();
    let cell = cell_2_1(Metrics::new(14.0));
    let is_shape = crate::text::with(|text| {
        crate::zui_paint::cells::shape((text, &mut shaped), c, cell, (RED, None))
    });
    is_shape.then_some(shaped)
}

/// Geist Mono has no `✓` or `✗`: written, they came from whichever
/// system font had them, and the GRAPH canvas looked different on each
/// machine (`shell::snapshot::graph_pinned`).
#[test]
fn status_marks_are_the_windows_shapes_not_a_system_fonts_glyphs() {
    for mark in ['✓', '✗', '●'] {
        let drawn = marked(mark);
        let shaped = shape_of(mark).unwrap_or_else(|| panic!("{mark} has a shape"));
        assert!(!drawn.is_empty(), "{mark} is drawn");
        assert_eq!(drawn, shaped, "{mark} is drawn as its shape");
    }
}

#[test]
fn a_mark_without_a_shape_is_written() {
    assert!(!marked('!').is_empty(), "the warning mark is written");
}

/// Geist Mono has no `⋯` either: a card's `⋯ 6 more` line, written
/// whole, took it from whichever system font had it.
#[test]
fn a_cards_more_line_begins_with_the_windows_ellipsis_not_a_system_fonts() {
    let shaped = shape_of('⋯').expect("⋯ has a shape");
    let rest = drawn_by(|pen, red| pen.write(" 6 more", (3.0, 1.0), red, Align::Left));
    assert!(!shaped.is_empty() && !rest.is_empty(), "both parts draw");
    let line = drawn_by(|pen, red| pen.write_marked("⋯ 6 more", (2.0, 1.0), red));
    assert_eq!(line, [shaped, rest].concat(), "the ⋯ is its shape");
}
