//! The UI's icons ([`aura_ui::icon::Icon`], IBM Carbon's outlines),
//! filled into the atlas and stamped from there like a glyph.
//!
//! An icon is a square of a whole, even number of pixels whose top-left
//! corner sits on a whole pixel, so it is drawn once per size and looks
//! the same wherever it lands. Carbon's lines are 2 units of its 32-unit
//! grid, so at most sizes they fall between pixels; each icon is drawn
//! at whichever half-pixel nudge leaves the most of its pixels fully
//! inked, which keeps its lines sharp rather than grey.
//!
//! Carbon's fold chevron turning on a click is [`Icon::FoldClosed`]'s
//! outline turned about the grid's centre: Carbon's `chevron--down` is
//! its `chevron--right` turned a quarter, so the turn starts and ends on
//! the two icons.

use super::outline::Outline;
use super::pen::stamp;
use crate::geom::{Color, Point, Rectangle, Size};
use crate::scene::{fill_round, Quad};
use crate::text::{Atlas, ShapeKey};
use aura_ui::design::{IconSize, ICON_BUTTON_RADIUS};
use aura_ui::icon::{Icon, Segment, GRID};
use tiny_skia::{FillRule, Paint, Pixmap, Transform};

/// Draw the icon `c` stands for across `cell` and the cell after it,
/// which must be blank (one cell is too narrow for an icon); `false`
/// when `c` stands for none.
pub(super) fn draw_char(
    out: &mut Vec<Quad>,
    atlas: &mut Atlas,
    c: char,
    cell: Rectangle,
    color: [u8; 4],
) -> bool {
    let two_cells = Rectangle {
        width: cell.width * 2.0,
        ..cell
    };
    let size = cell_size(cell);
    if let Some(icon) = Icon::from_char(c) {
        icon_in(out, atlas, icon, two_cells, size, color);
    } else if let Some(degrees) = super::carbon_turn_degrees(c) {
        let segments = turned(&Icon::FoldClosed.segments(), degrees);
        let shape = (u32::from(c), segments);
        stamp_segments(out, atlas, &shape, (two_cells, size), color);
    } else {
        return false;
    }
    true
}

/// `segments` turned `degrees` clockwise about the grid's centre.
fn turned(segments: &[Segment], degrees: f32) -> Vec<Segment> {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let middle = GRID / 2.0;
    let turn = |p: aura_ui::icon::Point| {
        let (dx, dy) = (p.x - middle, p.y - middle);
        aura_ui::icon::Point::new(middle + dx * cos - dy * sin, middle + dx * sin + dy * cos)
    };
    segments
        .iter()
        .map(|segment| match *segment {
            Segment::MoveTo(p) => Segment::MoveTo(turn(p)),
            Segment::LineTo(p) => Segment::LineTo(turn(p)),
            Segment::CubicTo(a, b, c) => Segment::CubicTo(turn(a), turn(b), turn(c)),
            Segment::Close => Segment::Close,
        })
        .collect()
}

/// The size an icon is drawn at from a cell: the largest even number of
/// pixels that fits two cells across and one down, 16 at the default
/// 14 px font.
pub fn cell_size(cell: Rectangle) -> f32 {
    IconSize::Small.pixels((cell.width, cell.height), (0.0, 0.0, 0.0))
}

/// The size of an icon in a title bar's box `rect`, its strokes `line`
/// pixels thick: as big as makes Carbon's 2-unit lines `line` pixels
/// thick (16 px at the default font), smaller in a box without room for
/// that and a `line` around it.
pub fn boxed_size(rect: Rectangle, line: f32) -> f32 {
    IconSize::Large.pixels((0.0, 0.0), (rect.width, rect.height, line))
}

/// The side of every icon button's square at `metrics`' font: the
/// design system's [`aura_ui::design::icon_button_side`], from the
/// font's cell, whatever the height a list row is painted at.
pub fn button_side(metrics: &crate::grid::Metrics) -> f32 {
    let cell = crate::theme::cell_size(metrics.font_size);
    aura_ui::design::icon_button_side(cell.height)
}

/// Columns of a small icon-only button: its glyph padded on each side.
const SMALL_ICON_COLUMNS: f32 = 3.0;

/// The box a button with words is lit in at `metrics`' font, for its
/// cells from `left` to `right` on a row whose top is at `top`: as tall
/// as the icon square ([`button_side`]) and centred on the row as it is,
/// across the cells and past each side as far as a small icon button's
/// square reaches past its three cells, its edges on whole pixels. The
/// grid's text buttons and the footer's context ring, which the window
/// draws itself, are lit in it, so they light as the icon buttons do.
pub fn text_button_box(
    metrics: &crate::grid::Metrics,
    (left, right): (f32, f32),
    top: f32,
) -> Rectangle {
    let side = button_side(metrics);
    let reach = ((side - SMALL_ICON_COLUMNS * metrics.cell.width) / 2.0).max(0.0);
    let (left, right) = ((left - reach).round(), (right + reach).round());
    let y = (top + (metrics.cell.height - side) / 2.0).round();
    Rectangle::new(
        Point::new(left, y),
        Size::new((right - left).max(0.0), side),
    )
}

/// A button's hover fill: `rect` in `color`, its corners rounded to
/// [`ICON_BUTTON_RADIUS`].
pub fn fill_button(out: &mut Vec<Quad>, rect: Rectangle, color: Color) {
    let Rectangle {
        x,
        y,
        width,
        height,
    } = rect;
    fill_round(out, x, y, width, height, color, ICON_BUTTON_RADIUS);
}

/// The stroke thickness of the window's lines and icons at `metrics`'
/// font: a pixel at the default 14 px. It is also the thickness of the
/// accent border under a shown tab, the panel bars' channel tabs and the
/// title bar's numbered tabs alike, so the two rows can't drift apart.
pub fn line_width(metrics: &crate::grid::Metrics) -> f32 {
    (metrics.font_size / 14.0).round().max(1.0)
}

/// Stamp `icon`, `size` pixels square, in the middle of `rect`.
pub fn icon_in(
    out: &mut Vec<Quad>,
    atlas: &mut Atlas,
    icon: Icon,
    rect: Rectangle,
    size: f32,
    color: [u8; 4],
) {
    let shape = (u32::from(icon.codepoint()), icon.segments());
    stamp_segments(out, atlas, &shape, (rect, size), color);
}

/// Stamp the outline `segments`, kept in the atlas as `shape`, `size`
/// pixels square in the middle of `rect`.
fn stamp_segments(
    out: &mut Vec<Quad>,
    atlas: &mut Atlas,
    (shape, segments): &(u32, Vec<Segment>),
    (rect, size): (Rectangle, f32),
    color: [u8; 4],
) {
    let size = size.round().max(1.0);
    let left = (rect.x + (rect.width - size) / 2.0).round();
    let top = (rect.y + (rect.height - size) / 2.0).round();
    let key = ShapeKey {
        shape: *shape,
        width: size.to_bits(),
        height: size.to_bits(),
        phase: [0, 0],
    };
    // A pixel more each way than the icon, for its nudge.
    let pixels = size as u32 + 1;
    let at = (left as i32, top as i32);
    stamp(out, atlas, key, at, (pixels, pixels), color, |pen| {
        let nudge = sharpest_nudge(segments, size);
        pen.fill(outline(segments, size, nudge));
    });
}

/// The icon's outline `size` pixels square, moved `nudge` pixels.
fn outline(segments: &[Segment], size: f32, (dx, dy): (f32, f32)) -> Outline {
    let scale = size / GRID;
    let at = |p: aura_ui::icon::Point| Point::new(p.x * scale + dx, p.y * scale + dy);
    let mut outline = Outline::new();
    for segment in segments {
        match *segment {
            Segment::MoveTo(p) => outline.move_to(at(p)),
            Segment::LineTo(p) => outline.line_to(at(p)),
            Segment::CubicTo(first, second, to) => outline.cubic_to(at(first), at(second), at(to)),
            Segment::Close => outline.close(),
        }
    }
    outline
}

/// The half-pixel nudge, across and down, that leaves the largest share
/// of the icon's inked pixels fully inked; no nudge when none does better.
fn sharpest_nudge(segments: &[Segment], size: f32) -> (f32, f32) {
    const NUDGES: [(f32, f32); 4] = [(0.0, 0.0), (0.5, 0.0), (0.0, 0.5), (0.5, 0.5)];
    let mut best = (NUDGES[0], ink(segments, size, NUDGES[0]));
    for nudge in NUDGES.into_iter().skip(1) {
        let (full, inked) = ink(segments, size, nudge);
        let (best_full, best_inked) = best.1;
        // full / inked > best_full / best_inked, without dividing.
        if u64::from(full) * u64::from(best_inked) > u64::from(best_full) * u64::from(inked) {
            best = (nudge, (full, inked));
        }
    }
    best.0
}

/// How many pixels the icon inks fully, and how many it inks at all.
fn ink(segments: &[Segment], size: f32, nudge: (f32, f32)) -> (u32, u32) {
    let pixels = size as u32 + 1;
    let (Some(mut pixmap), Some(path)) = (
        Pixmap::new(pixels, pixels),
        outline(segments, size, nudge).path.finish(),
    ) else {
        return (0, 0);
    };
    let mut paint = Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    paint.anti_alias = true;
    pixmap.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    let alphas = pixmap.data().iter().skip(3).step_by(4).copied();
    alphas.fold((0, 0), |(full, inked), alpha| {
        (
            full + u32::from(alpha == u8::MAX),
            inked + u32::from(alpha > 0),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Fill;
    use crate::text::TextSystem;

    const WHITE: [u8; 4] = [255; 4];

    /// Each pixel's coverage under the mask quads, keyed by where it is.
    fn coverage(quads: &[Quad], atlas: &Atlas) -> Vec<((i32, i32), u8)> {
        let mut pixels = Vec::new();
        for quad in quads.iter().filter(|q| q.fill == Fill::Mask) {
            for dy in 0..quad.h {
                for dx in 0..quad.w {
                    let (u, v) = (quad.u + dx, quad.v + dy);
                    let alpha = atlas.pixels()[((v * atlas.size().0 + u) * 4 + 3) as usize];
                    pixels.push(((quad.x + dx as i32, quad.y + dy as i32), alpha));
                }
            }
        }
        pixels
    }

    #[test]
    fn the_keys_circle_fills_its_hole_and_the_ring_stays_hollow() {
        // At 32 px a grid unit is a pixel: the dot is centred on
        // (22, 10), inside the head's ring, whose hole is empty around it.
        let mut text = TextSystem::new();
        let mut quads = Vec::new();
        let rect = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 32.0,
            height: 32.0,
        };
        icon_in(&mut quads, text.atlas_mut(), Icon::Key, rect, 32.0, WHITE);
        let pixels = coverage(&quads, text.atlas());
        let at = |x: i32, y: i32| {
            let found = pixels.iter().find(|(p, _)| *p == (x, y));
            found.map_or(0, |(_, alpha)| *alpha)
        };
        assert!(at(21, 9).min(at(22, 10)) > 200, "the dot is filled");
        assert_eq!(at(18, 13), 0, "the hole around it is empty");
    }

    #[test]
    fn every_icon_fills_its_two_cells_at_every_size() {
        // Cells of the default font and half again and twice its size.
        for (width, height, size) in [(8.4, 18.2, 16), (12.6, 27.3, 24), (16.8, 36.4, 32)] {
            let cell = Rectangle {
                x: 40.3,
                y: 20.6,
                width,
                height,
            };
            assert_eq!(cell_size(cell), size as f32);
            for icon in Icon::ALL {
                let mut text = TextSystem::new();
                let mut quads = Vec::new();
                let c = icon.codepoint();
                assert!(super::super::draw(
                    &mut quads,
                    text.atlas_mut(),
                    c,
                    cell,
                    WHITE
                ));
                let inked: Vec<_> = coverage(&quads, text.atlas())
                    .into_iter()
                    .filter(|(_, alpha)| *alpha > 0)
                    .collect();
                // The thinnest, Subtract, is one bar half the icon long.
                let least = size / 2;
                assert!(
                    inked.len() >= least,
                    "{icon:?} at {size} px: {}",
                    inked.len()
                );
                for ((x, y), _) in inked {
                    let (x, y) = (x as f32, y as f32);
                    assert!(
                        x >= cell.x - 1.0 && x < cell.x + 2.0 * width + 1.0,
                        "{icon:?}"
                    );
                    assert!(y >= cell.y - 1.0 && y < cell.y + height + 1.0, "{icon:?}");
                }
            }
        }
    }

    #[test]
    fn carbons_turning_chevron_starts_and_ends_on_the_fold_icons_inside_its_cells() {
        use super::super::{chevron_in, ChevronFace};
        let cell = Rectangle {
            x: 40.3,
            y: 20.6,
            width: 8.4,
            height: 18.2,
        };
        let inked = |c: char| {
            let mut text = TextSystem::new();
            let mut quads = Vec::new();
            assert!(super::super::draw(
                &mut quads,
                text.atlas_mut(),
                c,
                cell,
                WHITE
            ));
            let mut pixels = coverage(&quads, text.atlas());
            pixels.retain(|(_, alpha)| *alpha > 0);
            pixels.sort_unstable();
            pixels
        };
        let turn = |degrees| inked(chevron_in(ChevronFace::Carbon, degrees));
        assert_eq!(
            turn(0.0),
            inked(Icon::FoldClosed.codepoint()),
            "it starts right"
        );
        assert_eq!(
            turn(90.0),
            inked(Icon::FoldOpen.codepoint()),
            "and ends down"
        );
        for degrees in [10.0, 46.0, 70.0] {
            let pixels = turn(degrees);
            assert!(pixels.len() > 8, "{degrees}°");
            for ((x, y), _) in pixels {
                let (x, y) = (x as f32, y as f32);
                assert!(x >= cell.x - 1.0 && x < cell.x + 2.0 * cell.width + 1.0);
                assert!(y >= cell.y - 1.0 && y < cell.y + cell.height + 1.0);
            }
        }
    }

    #[test]
    fn the_plus_is_nudged_onto_whole_pixels() {
        // At 16 px Carbon's plus has bars a pixel wide that would sit
        // across two pixels, all of them grey. Nudged half a pixel each
        // way, each bar is one row or column of 9 pixels, sharing the
        // middle one: 7 fully inked and its two ends half.
        let mut text = TextSystem::new();
        let mut quads = Vec::new();
        let rect = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 16.0,
            height: 16.0,
        };
        icon_in(&mut quads, text.atlas_mut(), Icon::Add, rect, 16.0, WHITE);
        let pixels = coverage(&quads, text.atlas());
        let full = pixels.iter().filter(|(_, alpha)| *alpha == 255).count();
        let inked = pixels.iter().filter(|(_, alpha)| *alpha > 0).count();
        assert_eq!((full, inked), (13, 17));
        let segments = Icon::Add.segments();
        assert_eq!(sharpest_nudge(&segments, 16.0), (0.5, 0.5));
        assert_eq!(ink(&segments, 16.0, (0.0, 0.0)).0, 0, "no nudge: all grey");
    }

    #[test]
    fn the_external_link_icon_draws_an_arrow_and_no_box() {
        // At 32 px a grid unit is a pixel. Carbon's `launch` drew a box
        // from 4 to 28 with an arrow out of its corner; the external-link
        // icon is now only the arrow, inside 6..26.
        let mut text = TextSystem::new();
        let mut quads = Vec::new();
        let rect = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 32.0,
            height: 32.0,
        };
        icon_in(
            &mut quads,
            text.atlas_mut(),
            Icon::Launch,
            rect,
            32.0,
            WHITE,
        );
        let pixels = coverage(&quads, text.atlas());
        let at = |x: i32, y: i32| {
            let found = pixels.iter().find(|(p, _)| *p == (x, y));
            found.map_or(0, |(_, alpha)| *alpha)
        };
        assert!(at(25, 7) > 200, "the arrowhead's corner is inked");
        assert!(at(15, 16).max(at(16, 16)) > 200, "the shaft is inked");
        for (x, y) in [(4, 16), (16, 27), (27, 22)] {
            assert_eq!(at(x, y), 0, "no box side at ({x}, {y})");
        }
    }

    #[test]
    fn an_icon_sits_in_the_middle_of_its_box() {
        let mut text = TextSystem::new();
        let rect = Rectangle {
            x: 10.0,
            y: 4.0,
            width: 40.0,
            height: 30.0,
        };
        for icon in [Icon::Menu, Icon::Close, Icon::Computer] {
            let mut quads = Vec::new();
            icon_in(&mut quads, text.atlas_mut(), icon, rect, 16.0, WHITE);
            let inked: Vec<_> = coverage(&quads, text.atlas())
                .into_iter()
                .filter(|(_, alpha)| *alpha > 0)
                .map(|(at, _)| at)
                .collect();
            let left = inked.iter().map(|p| p.0).min().unwrap_or_default();
            let right = inked.iter().map(|p| p.0).max().unwrap_or_default() + 1;
            let top = inked.iter().map(|p| p.1).min().unwrap_or_default();
            let bottom = inked.iter().map(|p| p.1).max().unwrap_or_default() + 1;
            let middle = ((left + right) as f32 / 2.0, (top + bottom) as f32 / 2.0);
            assert!(
                (middle.0 - rect.center_x()).abs() <= 1.0,
                "{icon:?} {middle:?}"
            );
            assert!(
                (middle.1 - rect.center_y()).abs() <= 1.0,
                "{icon:?} {middle:?}"
            );
        }
    }
}
