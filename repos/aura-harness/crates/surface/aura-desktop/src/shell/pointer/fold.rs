//! Which rows a fold chevron opened or closed, so they can be drawn part
//! way while it turns.
//!
//! The click is the same one that turns the chevron. The rows under it
//! are compared with the frame before the click: what appeared, or
//! disappeared, at the top of that stretch is the part that moves, and
//! everything below it slides along. A list closing keeps the quads of
//! the rows it is hiding, painted as they were when it was open.

use super::Shell;
use crate::paint::{self, Fold, Painter};
use crate::scene::Quad;
use crate::text;
use aura_ui_terminal::{ContentRun, ListBand, ProseRow};
use ratatui::buffer::Cell;
use ratatui::layout::{Position, Rect};
use std::ops::Range;

impl Shell {
    /// The grid before this draw, when a press is watched for a chevron
    /// it flips. The list opens or closes against these rows.
    pub(in crate::shell) fn fold_prior(&self) -> Option<Prior> {
        self.pointer
            .turning
            .watching()
            .then(|| Prior::capture(self))
    }
}

/// Whether `symbol` is a fold arrow, and whether it points down.
fn arrow_of(symbol: &str) -> Option<bool> {
    match symbol {
        "▸" => Some(false),
        "▾" => Some(true),
        _ => None,
    }
}

/// The grid as it was drawn before the click, which is the list's other
/// length.
pub(in crate::shell) struct Prior {
    cells: Vec<Cell>,
    cols: u16,
    rows: u16,
    prose: Vec<ProseRow>,
    content: Vec<ContentRun>,
    panes: Vec<Rect>,
    lists: Vec<paint::PanelList>,
    bands: Vec<ListBand>,
}

impl Prior {
    /// Whether the arrow at `x`, `y` pointed down before the click.
    pub(in crate::shell) fn arrow_down(&self, x: u16, y: u16) -> Option<bool> {
        let index = usize::from(y) * usize::from(self.cols) + usize::from(x);
        self.cells
            .get(index)
            .and_then(|cell| arrow_of(cell.symbol()))
    }

    pub(in crate::shell) fn capture(shell: &Shell) -> Self {
        Self {
            cells: shell.cells.clone(),
            cols: shell.cols,
            rows: shell.rows,
            prose: shell.prose.clone(),
            content: shell.content.clone(),
            panes: shell.panes.clone(),
            lists: shell.lists.clone(),
            bands: shell.tabs.front().tui.list_bands().to_vec(),
        }
    }
}

/// The rows moving under a chevron, for as long as it turns.
#[derive(Debug)]
pub(in crate::shell) struct ListFold {
    columns: Range<usize>,
    start: u16,
    end: u16,
    shift: u16,
    opening: bool,
    children: Vec<Quad>,
}

impl ListFold {
    /// `fold` drawn `open` of the way, 0 shut and 1 open.
    pub(in crate::shell) fn view(&self, open: f32) -> Fold<'_> {
        Fold {
            columns: self.columns.clone(),
            start: self.start,
            end: self.end,
            shift: self.shift,
            opening: self.opening,
            open,
            children: &self.children,
        }
    }

    /// The rows `shell` just redrew under the chevron that flipped,
    /// against `prior`. `opening` is the way the chevron is turning.
    pub(in crate::shell) fn build(shell: &Shell, prior: &Prior, opening: bool) -> Option<Self> {
        let at = shell.pointer.turning.chevron()?;
        if !same_band(&prior.bands, shell.tabs.front().tui.list_bands(), at.y) {
            return None;
        }
        let (columns, end) = bounds(at, &shell.panes, &shell.lists)?;
        let start = at.y.saturating_add(1);
        if start >= end {
            return None;
        }
        let rows = start..end;
        let old = keys(
            &prior.cells,
            prior.cols,
            &prior.lists,
            &columns,
            rows.clone(),
        );
        let new = keys(&shell.cells, shell.cols, &shell.lists, &columns, rows);
        let (closed, open) = if opening { (&old, &new) } else { (&new, &old) };
        let shift = u16::try_from(shift_between(closed, open)?).ok()?;
        if start.saturating_add(shift) > end {
            return None;
        }
        let children = if opening {
            Vec::new()
        } else {
            hidden_rows(shell, prior, columns.clone(), start, shift)
        };
        Some(Self {
            columns,
            start,
            end,
            shift,
            opening,
            children,
        })
    }
}

/// The quads of the rows `prior` drew from `start`, `shift` of them.
fn hidden_rows(
    shell: &Shell,
    prior: &Prior,
    columns: Range<usize>,
    start: u16,
    shift: u16,
) -> Vec<Quad> {
    let (bar, chrome) = (&shell.bar, &shell.chrome);
    let view = paint::View {
        size: shell.window,
        cells: &prior.cells,
        cols: prior.cols,
        rows: prior.rows,
        prose: &prior.prose,
        content: &prior.content,
        panes: &prior.panes,
        bands: &prior.bands,
        lists: &prior.lists,
        cursor: None,
        metrics: shell.metrics,
        palette: shell.palette,
        bar,
        chrome,
        slide: None,
        slides: &[],
        canvas: None,
        workflow: None,
        context: None,
        fold: None,
    };
    text::with(|text| {
        let painted = Painter::default().paint_with(&view, text).quads.clone();
        paint::children_of(&painted, &view, columns, start, shift)
    })
}

/// The content columns and the first row that does not move, for the list
/// the chevron at `at` folds. A hosted list uses its own rows; anything
/// else, the panel's interior, inside the borders.
fn bounds(at: Position, panes: &[Rect], lists: &[paint::PanelList]) -> Option<(Range<usize>, u16)> {
    if let Some(list) = lists.iter().find(|list| list.covers(at.x, at.y)) {
        return Some((list.columns(), list.rows().end));
    }
    let pane = panes.iter().copied().find(|pane| pane.contains(at))?;
    let columns =
        usize::from(pane.x.saturating_add(1))..usize::from(pane.right().saturating_sub(1));
    let end = pane.bottom().saturating_sub(1);
    (end > at.y.saturating_add(1)).then_some((columns, end))
}

/// Whether `y` sits in the same stretched list before the click and after
/// it. A list whose pitch changed is left to jump, the chevron still turns.
fn same_band(prior: &[ListBand], current: &[ListBand], y: u16) -> bool {
    let sig = |bands: &[ListBand]| {
        bands
            .iter()
            .find(|band| band.rows.contains(&y))
            .map(|band| {
                (
                    band.columns.clone(),
                    band.rows.clone(),
                    band.shown,
                    band.tall,
                )
            })
    };
    sig(prior) == sig(current)
}

/// What each row of `rows` says, inside `columns`.
fn keys(
    cells: &[Cell],
    cols: u16,
    lists: &[paint::PanelList],
    columns: &Range<usize>,
    rows: Range<u16>,
) -> Vec<String> {
    rows.map(|y| row_key(visual(cells, cols, lists, y), columns))
        .collect()
}

/// Row `y` as it was painted: the hosted list's own cells when it has
/// them, else the grid's.
fn visual<'a>(cells: &'a [Cell], cols: u16, lists: &'a [paint::PanelList], y: u16) -> &'a [Cell] {
    if let Some(row) = lists.iter().find_map(|list| list.row(y, usize::from(cols))) {
        return row;
    }
    let width = usize::from(cols);
    let start = usize::from(y).saturating_mul(width);
    cells.get(start..start + width).unwrap_or(&[])
}

/// The text of `row` inside `columns`, with a spinner standing in for
/// whatever frame it was on, so a tick between the two frames does not
/// look like the row changed.
fn row_key(row: &[Cell], columns: &Range<usize>) -> String {
    let mut key = String::new();
    for x in columns.clone() {
        let Some(cell) = row.get(x) else {
            continue;
        };
        if spinner(cell.symbol()) {
            key.push('\u{FFFC}');
        } else {
            key.push_str(cell.symbol());
        }
    }
    key.trim_end().to_string()
}

/// Whether `symbol` is a spinner or a held spinner mark rather than text.
fn spinner(symbol: &str) -> bool {
    matches!(symbol, "\u{FDD0}" | "\u{FDD1}" | "\u{FDD2}")
        || symbol
            .chars()
            .any(|c| ('\u{2800}'..='\u{28FF}').contains(&c))
}

/// How many rows `open` has above the rows of `closed`: the rows a fold
/// inserted at the top of the list. The tail of `open` is the head of
/// `closed`, what slid down. When the closed list is blank below the
/// chevron, every row that is not blank was inserted.
fn shift_between(closed: &[String], open: &[String]) -> Option<usize> {
    let n = closed.len().min(open.len());
    let (closed, open) = (&closed[..n], &open[..n]);
    if n == 0 || closed == open {
        return None;
    }
    if let Some(shift) = (1..n).find(|&shift| open[shift..] == closed[..n - shift]) {
        return (open[..shift] != closed[..shift]).then_some(shift);
    }
    if closed.iter().all(|row| row.trim().is_empty())
        && open.iter().any(|row| !row.trim().is_empty())
    {
        let shift = open
            .iter()
            .position(|row| row.trim().is_empty())
            .unwrap_or(n);
        return (shift > 0).then_some(shift);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::shift_between;

    fn rows(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| (*line).to_string()).collect()
    }

    #[test]
    fn the_rows_a_fold_inserts_are_the_ones_above_the_rows_that_slid() {
        let closed = rows(&["next", "after", ""]);
        let open = rows(&["child", "next", "after"]);
        assert_eq!(shift_between(&closed, &open), Some(1));
        assert_eq!(
            shift_between(&open, &closed),
            None,
            "swapped, it is not an insert"
        );
        assert_eq!(shift_between(&closed, &closed), None);
    }

    #[test]
    fn rows_opened_into_blank_space_are_the_insert_too() {
        let closed = rows(&["", "", ""]);
        let open = rows(&["child", "more", ""]);
        assert_eq!(shift_between(&closed, &open), Some(2));
        assert_eq!(
            shift_between(&rows(&["", "", ""]), &rows(&["a", "b", "c"])),
            Some(3)
        );
    }

    #[test]
    fn a_row_rewritten_in_place_is_not_a_fold() {
        assert_eq!(
            shift_between(&rows(&["a", "b", ""]), &rows(&["c", "d", ""])),
            None
        );
    }
}
