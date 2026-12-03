//! Cells of the grid as pixels of the window, and painted quads cut to
//! the cells nothing covers.

use crate::geom::Point;
use crate::grid::Metrics;
use crate::scene::{Layers, Quad};
use ratatui::layout::Rect;

/// The pixels of `cells`, the grid's top left at `origin`: left, top,
/// right and bottom.
pub fn pixels_of(cells: Rect, (origin, metrics): (Point, &Metrics)) -> [f32; 4] {
    let (w, h) = (metrics.cell.width, metrics.cell.height);
    let edge = |at: f32, cells: u16, size: f32| (at + f32::from(cells) * size).round();
    [
        edge(origin.x, cells.x, w),
        edge(origin.y, cells.y, h),
        edge(origin.x, cells.right(), w),
        edge(origin.y, cells.bottom(), h),
    ]
}

/// `drawn` cut to the pixels of `open`, into `out`.
pub fn clip_into(drawn: &Layers, open: &[[i32; 4]], out: &mut Layers) {
    let cut = |quads: &[Quad], into: &mut Vec<Quad>| {
        for quad in quads {
            into.extend(
                open.iter()
                    .filter_map(|rect| crate::canvas::clipped(quad, *rect)),
            );
        }
    };
    cut(&drawn.under, &mut out.under);
    cut(&drawn.over, &mut out.over);
}
