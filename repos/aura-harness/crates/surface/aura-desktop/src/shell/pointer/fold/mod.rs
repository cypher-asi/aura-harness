//! Which rows a fold opened or closed, so the list can be drawn part way
//! while it moves.
//!
//! The rows that move are the panel's, borders included, from under its
//! title bar to its bottom border. The chat's lists sit under the chat
//! panel, in its column, and push it up as they grow, so theirs run from
//! under the chat's title bar to the bottom of the input box. Those rows
//! are matched with the frame before the click by what they say, in order,
//! the fold marker's row with the row it was on (`align`). A row both
//! frames have is drawn moving from where the frame before the click
//! painted it to where it is now, and the rows only one of them has open
//! or close between their neighbours. A row going is kept from the frame
//! before the click, painted as it was then.
//!
//! A notice under the lowest right panel is no row of its list: the rows
//! that move end above its raised border, and none is painted over it,
//! so it stays exactly where it is while the list folds above it.

mod align;

use super::Shell;
use crate::paint::{self, Fold, Painter};
use crate::scene::Quad;
use crate::text;
pub(super) use align::spinner;
use align::{align, keys, row_key, visual};
use aura_ui::design::FoldMotion;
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
    /// Where `prior` painted the rows: each one's top, then the bottom of
    /// the last, in window pixels
    was_tops: Vec<i32>,
    /// The row a notice under the rows starts on, which they stay above
    notice: Option<u16>,
    /// What `rows` said before the click and after it, which tells a
    /// fold that undoes another
    keys: [Vec<String>; 2],
    /// Whether the collapsible opens, rather than closes
    opens: bool,
}

impl ListFold {
    /// The rows drawn `at` of the way from before the click, 0, to now, 1,
    /// moving with `motion`.
    pub(in crate::shell) fn view(&self, motion: FoldMotion, at: f32) -> Fold<'_> {
        Fold {
            columns: self.columns.clone(),
            rows: self.rows.clone(),
            was: &self.was,
            gone: &self.gone,
            was_tops: &self.was_tops,
            notice: self.notice,
            opens: self.opens,
            at,
            motion,
        }
    }

    /// Whether this fold undoes `running`: it moves the same rows from
    /// what `running` made of them back to what they were, as a click on
    /// a collapsible still opening or closing does.
    pub(in crate::shell) fn reverses(&self, running: &Self) -> bool {
        let [before, after] = &self.keys;
        let [was, made] = &running.keys;
        self.columns == running.columns
            && self.rows == running.rows
            && before == made
            && after == was
    }

    /// The rows `shell` just redrew around the fold marker at `at`, which
    /// was on row `from` in `prior`, opening when `opens` says so, or, when
    /// nothing says, when more of its rows read anything now than before.
    /// `None` when nothing moved, or the rows cannot be matched. Rows move from where `prior` painted them, so a
    /// list whose rows were painted at another height before the click,
    /// as a band holding another number of headings is, moves too.
    pub(in crate::shell) fn build(
        shell: &Shell,
        prior: &Prior,
        at: Position,
        (from, opens): (u16, Option<bool>),
    ) -> Option<Self> {
        let (columns, rows, notice) = region(shell, at)?;
        if !rows.contains(&from) {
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
        let kept = kept_rows(&was, &rows);
        let all_kept = kept.iter().all(|&kept| kept);
        let (gone, was_tops) = with_prior_view(shell, prior, |view| {
            let tops = paint::row_tops(view, &columns, rows.clone());
            let gone = if all_kept {
                Vec::new()
            } else {
                gone_rows(view, &columns, rows.clone(), |y| {
                    !kept[usize::from(y - first)]
                })
            };
            (gone, tops)
        });
        Some(Self {
            columns,
            rows,
            was,
            gone,
            was_tops,
            notice,
            opens: opens.unwrap_or_else(|| written(&new) > written(&old)),
            keys: [old, new],
        })
    }
}

/// How many of the rows `keys` reads say anything.
fn written(keys: &[String]) -> usize {
    keys.iter().filter(|key| !key.is_empty()).count()
}

/// For each of `rows`, whether a row of this frame was drawn from it
/// before the click, as `was` says.
fn kept_rows(was: &[Option<u16>], rows: &Range<u16>) -> Vec<bool> {
    let mut kept = vec![false; rows.len()];
    for &row in was.iter().flatten() {
        kept[usize::from(row - rows.start)] = true;
    }
    kept
}

/// How many characters row `from` of `prior` and row `at.y` now start with
/// in common, inside the box `at` is in and with a fold chevron pointing
/// either way. The more, the likelier they are the same line, moved: a
/// header can say more folded than open.
pub(super) fn likeness(shell: &Shell, prior: &Prior, at: Position, from: u16) -> usize {
    let columns = region(shell, at).map_or(0..usize::from(shell.cols), |(columns, ..)| {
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

/// `then` with the view of the grid as `prior` drew it, for this
/// window.
fn with_prior_view<R>(shell: &Shell, prior: &Prior, then: impl FnOnce(&paint::View<'_>) -> R) -> R {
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
    then(&view)
}

/// The quads `view` paints on the rows of `rows` that `keep` holds,
/// inside `columns`, each with its row.
fn gone_rows(
    view: &paint::View<'_>,
    columns: &Range<usize>,
    rows: Range<u16>,
    keep: impl Fn(u16) -> bool,
) -> Vec<(u16, Quad)> {
    text::with(|text| {
        let mut painter = Painter::default();
        let quads = &painter.paint_with(view, text).quads;
        paint::rows_of(quads, view, columns, rows, keep)
    })
}

/// The columns, the panel's borders included, and the rows that move when
/// the list around the fold marker at `at` opens or closes: its panel's,
/// from under the title bar and the top border to the bottom border. Under
/// a panel, in its column, they run down to the bottom of the box the
/// marker is in: the chat's lists, down to the bottom of the input box.
/// A notice under the panel stays where it is: the rows end above its
/// raised border, the row also given third.
fn region(shell: &Shell, at: Position) -> Option<(Range<usize>, Range<u16>, Option<u16>)> {
    let tui = &shell.tabs.front().tui;
    let pane = tui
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
    let notice = tui
        .notice_area()
        .filter(|notice| notice.x < area.right() && area.x < notice.right())
        .map(|notice| notice.y)
        .filter(|y| (head..end).contains(y));
    let end = notice.unwrap_or(end);
    (head <= at.y && at.y < end).then(|| {
        let columns = usize::from(area.x)..usize::from(area.right());
        (columns, head..end, notice)
    })
}
