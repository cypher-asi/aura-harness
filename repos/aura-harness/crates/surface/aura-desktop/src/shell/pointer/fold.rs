//! Which rows a fold opened or closed, so the list can be drawn part way
//! while its chevron turns.
//!
//! The rows that move are the panel's, borders included, from under its
//! title bar to its bottom border. The chat's lists sit under the chat
//! panel, in its column, and push it up as they grow, so theirs run from
//! under the chat's title bar to the bottom of the input box. Those rows
//! are matched with the frame before the click by what they say, in order,
//! the fold marker's row with the row it was on. A row both frames have is
//! drawn moving from the one place to the other, and the rows only one of
//! them has open or close between their neighbours. A row going is kept
//! from the frame before the click, painted as it was then.

use super::Shell;
use crate::paint::{self, Fold, Painter};
use crate::scene::Quad;
use crate::text;
use aura_ui_terminal::{ContentRun, ListBand, ProseRow};
use ratatui::buffer::Cell;
use ratatui::layout::{Position, Rect};
use std::borrow::Cow;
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

/// Whether `symbol` is a fold arrow of either face, and whether it
/// points down.
fn arrow_of(symbol: &str) -> Option<bool> {
    crate::shapes::fold_arrow(symbol).map(|(down, _)| down)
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

/// The rows moving around a fold, for as long as it opens or closes.
#[derive(Debug)]
pub(in crate::shell) struct ListFold {
    columns: Range<usize>,
    rows: Range<u16>,
    was: Vec<Option<u16>>,
    gone: Vec<(u16, Quad)>,
}

impl ListFold {
    /// The rows drawn `at` of the way from before the click, 0, to now, 1.
    pub(in crate::shell) fn view(&self, at: f32) -> Fold<'_> {
        Fold {
            columns: self.columns.clone(),
            rows: self.rows.clone(),
            was: &self.was,
            gone: &self.gone,
            at,
        }
    }

    /// The rows `shell` just redrew around the fold marker at `at`, which
    /// was on row `from` in `prior`. `None` when nothing moved, or the rows
    /// cannot be matched: a list whose pitch changed is left to jump.
    pub(in crate::shell) fn build(
        shell: &Shell,
        prior: &Prior,
        at: Position,
        from: u16,
    ) -> Option<Self> {
        let (columns, rows) = region(shell, at)?;
        let current = shell.tabs.front().tui.list_bands();
        if !rows.contains(&from) || !same_bands(&prior.bands, current, &columns, &rows) {
            return None;
        }
        let inside = columns.start + 1..columns.end.saturating_sub(1);
        let old = keys(
            &prior.cells,
            prior.cols,
            &prior.lists,
            &inside,
            rows.clone(),
        );
        let new = keys(
            &shell.cells,
            shell.cols,
            &shell.lists,
            &inside,
            rows.clone(),
        );
        let first = rows.start;
        let was: Vec<Option<u16>> = align(&old, &new, from - first, at.y - first)
            .into_iter()
            .map(|row| row.map(|row| first + row))
            .collect();
        if was.iter().zip(rows.clone()).all(|(&was, y)| was == Some(y)) {
            return None;
        }
        let mut kept = vec![false; rows.len()];
        for &row in was.iter().flatten() {
            kept[usize::from(row - first)] = true;
        }
        let gone = if kept.iter().all(|&kept| kept) {
            Vec::new()
        } else {
            gone_rows(shell, prior, &columns, rows.clone(), |y| {
                !kept[usize::from(y - first)]
            })
        };
        Some(Self {
            columns,
            rows,
            was,
            gone,
        })
    }
}

/// How many characters row `from` of `prior` and row `at.y` now start with
/// in common, inside the box `at` is in and with a fold chevron pointing
/// either way. The more, the likelier they are the same line, moved: a
/// header can say more folded than open.
pub(super) fn likeness(shell: &Shell, prior: &Prior, at: Position, from: u16) -> usize {
    let columns = region(shell, at).map_or(0..usize::from(shell.cols), |(columns, _)| {
        columns.start + 1..columns.end.saturating_sub(1)
    });
    let old = visual(&prior.cells, prior.cols, &prior.lists, from);
    let new = visual(&shell.cells, shell.cols, &shell.lists, at.y);
    let (old, new) = (row_key(&old, &columns), row_key(&new, &columns));
    old.chars()
        .zip(new.chars())
        .take_while(|(old, new)| old == new)
        .count()
}

/// The quads `prior` painted on the rows of `rows` that `keep` holds,
/// inside `columns`, each with its row.
fn gone_rows(
    shell: &Shell,
    prior: &Prior,
    columns: &Range<usize>,
    rows: Range<u16>,
    keep: impl Fn(u16) -> bool,
) -> Vec<(u16, Quad)> {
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
        chat: None,
    };
    text::with(|text| {
        let mut painter = Painter::default();
        let quads = &painter.paint_with(&view, text).quads;
        paint::rows_of(quads, &view, columns, rows, keep)
    })
}

/// The columns, the panel's borders included, and the rows that move when
/// the list around the fold marker at `at` opens or closes: its panel's,
/// from under the title bar and the top border to the bottom border. Under
/// a panel, in its column, they run down to the bottom of the box the
/// marker is in: the chat's lists, down to the bottom of the input box.
fn region(shell: &Shell, at: Position) -> Option<(Range<usize>, Range<u16>)> {
    let pane = shell
        .tabs
        .front()
        .tui
        .pane_chrome()
        .iter()
        .filter(|pane| (pane.area.x..pane.area.right()).contains(&at.x) && pane.area.y <= at.y)
        .max_by_key(|pane| pane.area.y)?;
    let area = pane.area;
    let head = if pane.bar.height > 0 {
        pane.bar.bottom()
    } else {
        area.y
    }
    .saturating_add(1);
    let end = if area.contains(at) {
        area.bottom().saturating_sub(1)
    } else {
        (at.y..shell.rows).find(|&y| {
            visual(&shell.cells, shell.cols, &shell.lists, y)
                .get(usize::from(area.x))
                .is_some_and(|cell| cell.symbol() == "└")
        })?
    };
    (head <= at.y && at.y < end)
        .then(|| (usize::from(area.x)..usize::from(area.right()), head..end))
}

/// Whether the stretched lists over `columns` and `rows` are the same
/// before the click and after it, so a row is as tall in both.
fn same_bands(
    prior: &[ListBand],
    current: &[ListBand],
    columns: &Range<usize>,
    rows: &Range<u16>,
) -> bool {
    let over = |bands: &[ListBand]| {
        bands
            .iter()
            .filter(|band| {
                usize::from(band.columns.start) < columns.end
                    && columns.start < usize::from(band.columns.end)
                    && band.rows.start < rows.end
                    && rows.start < band.rows.end
            })
            .map(|band| {
                (
                    band.columns.clone(),
                    band.rows.clone(),
                    band.shown,
                    band.tall,
                    band.lead,
                )
            })
            .collect::<Vec<_>>()
    };
    over(prior) == over(current)
}

/// What each row of `rows` says, inside `columns`.
fn keys(
    cells: &[Cell],
    cols: u16,
    lists: &[paint::PanelList],
    columns: &Range<usize>,
    rows: Range<u16>,
) -> Vec<String> {
    rows.map(|y| row_key(&visual(cells, cols, lists, y), columns))
        .collect()
}

/// Row `y` as it was painted: the grid's, with the hosted lists' own
/// cells in the columns they left blank on it.
fn visual<'a>(cells: &'a [Cell], cols: u16, lists: &[paint::PanelList], y: u16) -> Cow<'a, [Cell]> {
    let width = usize::from(cols);
    let start = usize::from(y).saturating_mul(width);
    paint::panels::shown_row(lists, y, cells.get(start..start + width).unwrap_or(&[]))
}

/// The text of `row` inside `columns`, with one mark standing in for
/// whatever frame a spinner was on, and another for a fold chevron
/// whichever way it points, so neither looks like the row changed.
fn row_key(row: &[Cell], columns: &Range<usize>) -> String {
    let mut key = String::new();
    for x in columns.clone() {
        let Some(cell) = row.get(x) else {
            continue;
        };
        let symbol = cell.symbol();
        if spinner(symbol) {
            key.push('\u{FFFC}');
        } else if chevron(symbol) {
            key.push('▸');
        } else {
            key.push_str(symbol);
        }
    }
    key.trim_end().to_string()
}

/// Whether `symbol` is a spinner or a held spinner mark rather than text.
pub(super) fn spinner(symbol: &str) -> bool {
    matches!(symbol, "\u{FDD0}" | "\u{FDD1}" | "\u{FDD2}")
        || symbol
            .chars()
            .any(|c| ('\u{2800}'..='\u{28FF}').contains(&c))
}

/// Whether `symbol` is a fold chevron of either face, pointing either way
/// or part way round.
fn chevron(symbol: &str) -> bool {
    let mut chars = symbol.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if crate::shapes::is_chevron(c))
}

/// For each row of `new`, the row of `old` it was: as many rows that read
/// the same as can be paired in order, with the marker's row `from` of
/// `old` paired with its row `to` of `new`. Rows are counted from the
/// first that moves.
fn align(old: &[String], new: &[String], from: u16, to: u16) -> Vec<Option<u16>> {
    let mut was = vec![None; new.len()];
    let (from, to) = (usize::from(from), usize::from(to));
    if from >= old.len() || to >= new.len() {
        return was;
    }
    pair(&old[..from], &new[..to], (0, 0), &mut was);
    was[to] = u16::try_from(from).ok();
    pair(
        &old[from + 1..],
        &new[to + 1..],
        (from + 1, to + 1),
        &mut was,
    );
    was
}

/// Pair as many rows of `old` with rows of `new` that read the same as can
/// be, in order. `old` starts at row `at.0`, `new` at row `at.1`.
fn pair(old: &[String], new: &[String], at: (usize, usize), was: &mut [Option<u16>]) {
    let width = new.len() + 1;
    // How many rows `old[i..]` and `new[j..]` have in common, at
    // `i * width + j`.
    let mut common = vec![0_u16; (old.len() + 1) * width];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            common[i * width + j] = if old[i] == new[j] {
                common[(i + 1) * width + j + 1] + 1
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < old.len() && j < new.len() {
        if old[i] == new[j] {
            was[at.1 + j] = u16::try_from(at.0 + i).ok();
            (i, j) = (i + 1, j + 1);
            continue;
        }
        let (without_old, without_new) = (common[(i + 1) * width + j], common[i * width + j + 1]);
        // Of two ways to pair as many, the one that leaves the blank row to
        // pair: a list opening puts its rows in ahead of the blank ones it
        // pushes out, and closing takes them out ahead of the blank ones it
        // pulls in.
        if without_old > without_new || (without_old == without_new && !old[i].is_empty()) {
            i += 1;
        } else {
            j += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::align;

    fn rows(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| (*line).to_string()).collect()
    }

    #[test]
    fn a_list_opening_under_its_header_pairs_the_rows_it_pushed_down() {
        let closed = rows(&["▸ header", "next", "after", "", ""]);
        let open = rows(&["▸ header", "child", "more", "next", "after"]);
        assert_eq!(
            align(&closed, &open, 0, 0),
            [Some(0), None, None, Some(1), Some(2)]
        );
        assert_eq!(
            align(&open, &closed, 0, 0),
            [Some(0), Some(3), Some(4), None, None],
            "closing, the rows under it come back up"
        );
    }

    #[test]
    fn a_list_growing_up_into_the_chat_pairs_the_rows_it_pushed_up() {
        let closed = rows(&["gone", "chat", "▸ header", "input", "footer"]);
        let open = rows(&["chat", "▸ header", "child", "input", "footer"]);
        assert_eq!(
            align(&closed, &open, 2, 1),
            [Some(1), Some(2), None, Some(3), Some(4)]
        );
        assert_eq!(
            align(&open, &closed, 1, 2),
            [None, Some(0), Some(1), Some(3), Some(4)],
            "closing, the chat comes back down"
        );
    }

    #[test]
    fn a_list_with_blank_rows_under_it_pushes_them_out_instead_of_writing_over_one() {
        let closed = rows(&["▸ a0", "", "", "", "+ New"]);
        let open = rows(&["▸ a0", "a1", "", "", "+ New"]);
        assert_eq!(
            align(&closed, &open, 0, 0),
            [Some(0), None, Some(1), Some(2), Some(4)],
            "a1 comes in under a0, and the blank rows slide down"
        );
        assert_eq!(
            align(&open, &closed, 0, 0),
            [Some(0), Some(2), Some(3), None, Some(4)],
            "a1 goes, and the blank rows slide up"
        );
    }

    #[test]
    fn the_marker_rows_pair_even_when_they_read_differently() {
        let before = rows(&["a", "▸ 2 done", "b"]);
        let after = rows(&["a", "▸ done", "c", "b"]);
        assert_eq!(
            align(&before, &after, 1, 1),
            [Some(0), Some(1), None, Some(2)]
        );
    }
}
