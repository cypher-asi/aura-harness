//! The rows of typed text as drawn, handed to the App so the pointer
//! can select by them (`app/input_pointer/cells.rs`).

use super::{Plan, TextArea};
use crate::app::InputCells;

/// The shown rows of `plan` as laid out in `text`: where each starts in
/// what is typed, and what it reads.
pub(super) fn input_cells(plan: &Plan<'_>, text: &TextArea) -> InputCells {
    let mut rows: Vec<(usize, String)> = Vec::with_capacity(plan.rows.len());
    for (index, spans) in plan.rows.iter().enumerate() {
        let read: String = spans.iter().map(|span| span.content.as_ref()).collect();
        // The row past a full last row starts where the text ends.
        let start = plan.starts.get(plan.shown.top + index).copied();
        let start = start.unwrap_or_else(|| {
            rows.last()
                .map_or(0, |(start, read)| start + read.chars().count())
        });
        rows.push((start, read));
    }
    InputCells {
        x: text.x,
        y: text.y,
        rows,
    }
}
