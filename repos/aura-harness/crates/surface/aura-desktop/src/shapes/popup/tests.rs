use super::*;
use crate::scene::Fill;
use crate::text::TextSystem;

const WHITE: [u8; 4] = [255; 4];

/// A cell 8.4 by 18 pixels at `(16.8, 36)`: from pixel (17, 36) to
/// (25, 54) once snapped; one light line is a pixel.
fn cell() -> Rectangle {
    Rectangle {
        x: 16.8,
        y: 36.0,
        width: 8.4,
        height: 18.0,
    }
}

/// How much of pixel `(x, y)` the quads cover, 0 to 255.
fn coverage(quads: &[Quad], atlas: &Atlas, x: i32, y: i32) -> u8 {
    quads
        .iter()
        .filter(|q| {
            let (w, h) = (i32::try_from(q.w).unwrap(), i32::try_from(q.h).unwrap());
            x >= q.x && y >= q.y && x < q.x + w && y < q.y + h
        })
        .map(|q| match q.fill {
            Fill::Solid => q.color[3],
            _ => {
                let u = q.u + u32::try_from(x - q.x).unwrap();
                let v = q.v + u32::try_from(y - q.y).unwrap();
                atlas.pixels()[((v * atlas.size().0 + u) * 4 + 3) as usize]
            }
        })
        .max()
        .unwrap_or(0)
}

/// What `draw` makes of `edge`'s hosted character in [`cell`], as a test
/// of which pixels it covers.
fn border(edge: PopupEdge) -> impl Fn(i32, i32) -> u8 {
    let c = edge.hosted().chars().next().unwrap();
    let mut text = TextSystem::new();
    let mut quads = Vec::new();
    assert!(super::super::draw(
        &mut quads,
        text.atlas_mut(),
        c,
        cell(),
        WHITE
    ));
    move |x, y| coverage(&quads, text.atlas(), x, y)
}

/// The fill [`popup_corner_fill`] stamps for `edge` in [`cell`].
fn fill(edge: PopupEdge) -> impl Fn(i32, i32) -> u8 {
    let c = edge.hosted().chars().next().unwrap();
    let mut text = TextSystem::new();
    let mut quads = Vec::new();
    assert!(popup_corner_fill(
        &mut quads,
        text.atlas_mut(),
        c,
        cell(),
        WHITE
    ));
    move |x, y| coverage(&quads, text.atlas(), x, y)
}

#[test]
fn a_side_is_one_light_line_flush_with_its_outer_side() {
    let (x0, y0, x1, y1) = (17, 36, 25, 54);
    let top = border(PopupEdge::Top);
    for x in x0..x1 {
        assert_eq!((top(x, y0), top(x, y0 + 1)), (255, 0), "{x}");
    }
    let right = border(PopupEdge::Right);
    for y in y0..y1 {
        assert_eq!((right(x1 - 1, y), right(x1 - 2, y)), (255, 0), "{y}");
    }
}

#[test]
fn a_corner_is_one_line_rounded_at_its_outer_corner() {
    let (x0, y0, x1, y1) = (17, 36, 25, 54);
    let corner = border(PopupEdge::TopLeft);
    assert!(corner(x0, y0) < 64, "the outer corner is cut away");
    // Past the curve it runs along both outer sides, a line thick.
    for x in x0 + 4..x1 {
        assert_eq!((corner(x, y0), corner(x, y0 + 1)), (255, 0), "{x}");
    }
    for y in y0 + 4..y1 {
        assert_eq!((corner(x0, y), corner(x0 + 1, y)), (255, 0), "{y}");
    }
    assert!(corner(x0 + 1, y0 + 1) > 0, "the curve turns there");
    assert_eq!(corner(x0 + 4, y0 + 4), 0, "nothing inside");

    // The same drawing, turned, in the other corners.
    let other = border(PopupEdge::BottomRight);
    assert!(other(x1 - 1, y1 - 1) < 64, "its outer corner cut away");
    assert_eq!(other(x1 - 6, y1 - 1), 255, "along its bottom");
    assert_eq!(other(x1 - 1, y1 - 6), 255, "down its right side");
    assert_eq!(other(x0 + 2, y0 + 2), 0, "nothing inside");
}

#[test]
fn a_corners_fill_follows_the_curve_and_covers_the_rest_of_its_cell() {
    let (x0, y0, x1, y1) = (17, 36, 25, 54);
    for (edge, outer, inner) in [
        (PopupEdge::TopLeft, (x0, y0), (x1 - 1, y1 - 1)),
        (PopupEdge::TopRight, (x1 - 1, y0), (x0, y1 - 1)),
        (PopupEdge::BottomLeft, (x0, y1 - 1), (x1 - 1, y0)),
        (PopupEdge::BottomRight, (x1 - 1, y1 - 1), (x0, y0)),
    ] {
        let fill = fill(edge);
        assert!(fill(outer.0, outer.1) < 64, "{edge:?}: none outside");
        assert_eq!(
            fill(inner.0, inner.1),
            255,
            "{edge:?}: the cell's inner corner"
        );
        let middle = ((x0 + x1) / 2, (y0 + y1) / 2);
        assert_eq!(fill(middle.0, middle.1), 255, "{edge:?}: its middle");
    }
}

#[test]
fn only_the_corners_have_a_fill_of_their_own() {
    let mut text = TextSystem::new();
    let mut quads = Vec::new();
    for edge in PopupEdge::ALL {
        let c = edge.hosted().chars().next().unwrap();
        let filled = popup_corner_fill(&mut quads, text.atlas_mut(), c, cell(), WHITE);
        assert_eq!(filled, edge.is_corner(), "{edge:?}");
    }
    assert!(!popup_corner_fill(
        &mut quads,
        text.atlas_mut(),
        '╭',
        cell(),
        WHITE
    ));
}
