//! What a text selection changes on a row: its colors, never its layout.
//!
//! A drag over the grid marks the cells it selects ([`selected_cell_style`]):
//! the accent behind them under `REVERSED`. A content-face run or a prose
//! row is laid out in the proportional face, so its glyphs do not sit on
//! their cells. Were the selection's backgrounds to decide that layout, a
//! run partly selected would fall back to the grid and its monospace
//! face, and its words, and the cut with `…` after them, would jump as
//! the drag goes. So here a run's layout reads only its unselected
//! cells, the cells under its glyphs keep the run's own background, and
//! the selection is filled behind the glyphs it took, where they are set
//! ([`super::content`]).
//!
//! [`selected_cell_style`]: aura_ui_terminal::components::selected_cell_style

use super::{Look, Row};
use crate::geom::Color;
use ratatui::buffer::{Cell, CellDiffOption};
use ratatui::style::Modifier;
use std::ops::Range;

/// Whether `cell` is selected text: [`selected_cell_style`] marks it `REVERSED`.
///
/// [`selected_cell_style`]: aura_ui_terminal::components::selected_cell_style
pub(in crate::paint) fn is_selected(cell: &Cell) -> bool {
    cell.modifier.contains(Modifier::REVERSED)
}

/// The background the cells of `run` of `row` are set on, apart from a
/// selection over them: the one their unselected cells share, or the
/// selection's own while it takes them all; `None` when the unselected
/// cells differ, and the run stays on the grid.
pub(in crate::paint) fn run_background(row: &Row<'_>, run: &Range<usize>) -> Option<Color> {
    let end = run.end.min(row.looks.len()).min(row.cells.len());
    let columns = run.start.min(end)..end;
    let mut unselected = columns
        .clone()
        .filter(|&col| !is_selected(&row.cells[col]))
        .map(|col| row.looks[col].bg);
    match unselected.next() {
        Some(bg) => unselected.all(|other| other == bg).then_some(bg),
        None => row.looks.get(columns.start).map(|look| look.bg),
    }
}

/// The `content` runs inside `columns` and outside `flow`, each on one
/// background apart from a selection, so they are set in the
/// proportional face ([`run_background`]).
pub(super) fn grid_content(
    row: &Row<'_>,
    content: &[Range<usize>],
    columns: &Range<usize>,
    flow: &Range<usize>,
) -> Vec<Range<usize>> {
    content
        .iter()
        .filter_map(|run| {
            let start = run.start.max(columns.start);
            let end = run.end.min(columns.end);
            (start < end && (flow.end <= start || end <= flow.start)).then_some(start..end)
        })
        .filter(|run| run_background(row, run).is_some())
        .collect()
}

/// The column the text of a content `run` of `row` may reach: on over
/// the blanks after it that share its background, selected or not,
/// before `limit`, short of the last of them, so it keeps a cell's gap
/// to what follows.
pub(in crate::paint) fn room_after(row: &Row<'_>, run: &Range<usize>, limit: usize) -> usize {
    let Some(bg) = run_background(row, run).or_else(|| row.looks.get(run.start).map(|l| l.bg))
    else {
        return run.end;
    };
    let blanks = (run.end..limit)
        .take_while(|&col| {
            let cell = &row.cells[col];
            cell.diff_option != CellDiffOption::Skip
                && cell.symbol().trim().is_empty()
                && (row.looks[col].bg == bg || is_selected(cell))
        })
        .count();
    run.end + blanks.saturating_sub(1)
}

/// `row`'s looks with each selected cell of the proportional `runs` on
/// its run's background, for the grid's backgrounds: the selection is
/// filled behind those runs' glyphs instead. `None` when no such cell is
/// selected.
pub(super) fn under_selection(row: &Row<'_>, runs: &[Range<usize>]) -> Option<Vec<Look>> {
    let mut looks: Option<Vec<Look>> = None;
    for run in runs {
        let Some(bg) = run_background(row, run) else {
            continue;
        };
        for col in run.clone() {
            let selected = row.cells.get(col).is_some_and(is_selected);
            if selected && row.looks.get(col).is_some_and(|look| look.bg != bg) {
                let looks = looks.get_or_insert_with(|| row.looks.to_vec());
                looks[col].bg = bg;
            }
        }
    }
    looks
}
