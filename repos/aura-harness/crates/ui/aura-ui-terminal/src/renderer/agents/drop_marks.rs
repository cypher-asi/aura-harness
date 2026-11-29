//! Where a dragged project or agent goes in the PROJECTS tab: the gap row
//! between two projects when there is one, else the row above the edge.
//! Drawing the line is the shared `components::drop_mark`.

use crate::app::ProjectListRow;
use crate::components::DropLine;

/// How to draw the edge just above list row `edge`: across the gap row
/// beside it when there is one, else under the row above it. `None` above
/// the first row, where there is no row to draw on.
pub(super) fn drop_line_at(rows: &[ProjectListRow], edge: usize) -> Option<DropLine> {
    let above = edge.checked_sub(1);
    if let Some(above) = above.filter(|&above| rows.get(above) == Some(&ProjectListRow::Gap)) {
        return Some(DropLine::Rule(above));
    }
    if rows.get(edge) == Some(&ProjectListRow::Gap) {
        return Some(DropLine::Rule(edge));
    }
    above.map(DropLine::Under)
}
