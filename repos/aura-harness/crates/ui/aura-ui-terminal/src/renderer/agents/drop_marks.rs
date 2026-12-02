//! Where a dragged project or agent goes in the PROJECTS tab: under the
//! row above the edge. Drawing the line is the shared
//! `components::drop_mark`.

use crate::components::DropLine;

/// How to draw the edge just above list row `edge`: under the row above
/// it. `None` above the first row, where there is no row to draw on.
/// Projects sit right under each other, so every edge, between two
/// projects too, is drawn under a row.
pub(super) fn drop_line_at(edge: usize) -> Option<DropLine> {
    edge.checked_sub(1).map(DropLine::Under)
}
