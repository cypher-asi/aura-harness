//! Lists drawn at their taller pitch.
//!
//! The terminal UI lays each such list out in the rows that fit at
//! [`ListBand::tall`] and records it as a [`ListBand`]. Here the band's
//! drawn rows share its pixel span, so nothing is left blank under the
//! last whole item, and a band against a panel's horizontal border runs
//! on to that stroke. The band's columns include its panel's borders, so
//! they stretch with the rows.
//!
//! What was drawn over a band after the panels (a menu, a notice) is
//! painted where the grid has it, at a cell's height and in the faces the
//! grid gives it, over everything else, and the stretched rows come from
//! the band's own copy of its cells, so the menu is not stretched under
//! itself. Its cells start from the screen's background, so a notice with
//! no fill of its own hides the stretched rows under it as well as a
//! menu's fill does. The pointer is mapped back the same way
//! ([`cell_in_bands`]).
//!
//! A side panel's list the desktop draws from its view
//! ([`super::panels`]) gives the band its rows and their content-face
//! columns instead of the grid.
//!
//! A flat band, REPO's filter strip, has rows a grid row tall: nothing in
//! it is stretched, so it is painted as the grid's rows are, from its
//! view's cells where nothing was drawn over them, and from the grid's
//! where something was. A side panel's info document is a band of
//! single-line list rows, painted as a list's are.

// Cell coordinates become pixel positions.
#![allow(clippy::cast_precision_loss)]

mod pinned;
mod pitch;
mod rows;

pub(super) use rows::row_top;

use super::bleed::Borders;
use super::brush::{Brush, Row};
use super::{Painted, Painter};
use crate::geom::{Point, Rectangle, Size};
use crate::grid::Metrics;
use crate::scene::{Layers, RowCache};
use crate::shapes::Side;
use crate::zui_paint::solid;
use aura_ui_terminal::CellRun;
use aura_ui_terminal::ListBand;
use ratatui::buffer::Cell;
use ratatui::layout::Position;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;

/// Add to `cuts` the edges of the bands crossing screen row `y` and of
/// the spans drawn over them, so each piece is inside a band or out of
/// it, and covered or not.
pub(super) fn cut_bands(cuts: &mut Vec<usize>, bands: &[ListBand], y: u16, cells: &[Cell]) {
    let len = cells.len();
    let before = cuts.len();
    let crosses = |band: &&ListBand| band.rows.contains(&y) || is_pinned_row(band, y);
    for band in bands.iter().filter(crosses) {
        let (start, end) = (
            usize::from(band.columns.start),
            usize::from(band.columns.end),
        );
        cuts.extend([start, end]);
        // An edge column holding its panel's border line is a piece of its
        // own, so the fills beside it run on to the line
        // (`Borders::within`).
        if end - start > 2 {
            if is_border(cells, start, Side::Right) {
                cuts.push(start + 1);
            }
            if is_border(cells, end - 1, Side::Left) {
                cuts.push(end - 1);
            }
        }
        for span in band.covered(y) {
            cuts.extend([usize::from(span.start), usize::from(span.end)]);
        }
    }
    if cuts.len() > before {
        cuts.retain(|&c| c <= len);
        cuts.sort_unstable();
        cuts.dedup();
    }
}

/// Whether the cell in column `col` of `cells` holds an upright line with
/// nothing branching off it to the `inner` side: a panel's side border.
fn is_border(cells: &[Cell], col: usize, inner: Side) -> bool {
    let mut chars = cells.get(col).map(Cell::symbol).unwrap_or_default().chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return false;
    };
    let cell = Rectangle::new(Point::new(0.0, 0.0), Size::new(1.0, 1.0));
    crate::shapes::upright_line(c, cell, inner).is_some()
}

/// Whether screen row `y` is `band`'s pinned row, right under its rows.
fn is_pinned_row(band: &ListBand, y: u16) -> bool {
    band.pinned && band.rows.end == y
}

/// The band the piece `columns` of screen row `y` is inside, if any.
pub(super) fn band_at<'a>(
    bands: &'a [ListBand],
    y: u16,
    columns: &Range<usize>,
) -> Option<&'a ListBand> {
    bands.iter().find(|band| {
        band.rows.contains(&y)
            && usize::from(band.columns.start) <= columns.start
            && columns.end <= usize::from(band.columns.end)
    })
}

/// Row `y`'s cells with the band's columns as the panels drew them.
fn as_drawn(cells: &[Cell], band: &ListBand, y: u16) -> Vec<Cell> {
    let mut row = cells.to_vec();
    let start = usize::from(band.columns.start);
    for (at, cell) in band.row(y).iter().enumerate() {
        if let Some(slot) = row.get_mut(start + at) {
            slot.clone_from(cell);
        }
    }
    row
}

/// A piece's cells, its content-face columns and its centred icons and
/// held shimmers.
type Source<'r> = (Cow<'r, [Cell]>, Cow<'r, [Range<usize>]>, &'r [CellRun]);

/// A list's own row: [`Source`], owned.
type Viewed = (Vec<Cell>, Vec<Range<usize>>, Vec<CellRun>);

/// The cells the piece `columns` of `row`, inside `band`, is painted
/// from, and the row's content-face columns and marks: the list's own row where the
/// desktop draws the list from its view, else the grid's, with the band's
/// copy of what the panels drew where something was drawn over it.
fn source<'r>(row: &'r Painted<'_>, band: &ListBand, columns: &Range<usize>) -> Source<'r> {
    let drawn = row
        .lists
        .iter()
        .filter(|list| list.holds(band, columns))
        .find_map(|list| {
            let cells = list.row(row.y, row.cells.len())?;
            Some((cells, list.content(row.y), list.marks(row.y)))
        });
    if let Some((cells, content, marks)) = drawn {
        return (Cow::Borrowed(cells), uncovered(content, band, row.y), marks);
    }
    let grid = (grid_cells(row, band), Cow::Borrowed(&row.content[..]));
    (grid.0, grid.1, &row.marks[..])
}

/// The content-face columns `content` of a list's row `y` in `band`, cut
/// where something was drawn over the row: its text stops at a menu's
/// edge, as the grid's does where the menu took its cells.
fn uncovered<'r>(content: &'r [Range<usize>], band: &ListBand, y: u16) -> Cow<'r, [Range<usize>]> {
    let covered: Vec<Range<usize>> = band
        .covered(y)
        .map(|span| usize::from(span.start)..usize::from(span.end))
        .collect();
    if covered.is_empty() {
        return Cow::Borrowed(content);
    }
    let mut cut = Vec::with_capacity(content.len() + covered.len());
    for run in content {
        let mut start = run.start;
        for span in &covered {
            if span.end <= start || run.end <= span.start {
                continue;
            }
            if start < span.start {
                cut.push(start..span.start);
            }
            start = span.end;
        }
        if start < run.end {
            cut.push(start..run.end);
        }
    }
    Cow::Owned(cut)
}

/// The cells of `row`, inside `band`, that no list's view holds are
/// painted from: the grid's, with the band's copy of what the panels
/// drew where something was drawn over it.
fn grid_cells<'r>(row: &'r Painted<'_>, band: &ListBand) -> Cow<'r, [Cell]> {
    if band.covered(row.y).next().is_some() {
        Cow::Owned(as_drawn(row.cells, band, row.y))
    } else {
        Cow::Borrowed(row.cells)
    }
}

/// The pieces of stretched rows already painted, one cache for each line
/// height: a piece is only reused at the height it was built for, so a
/// row a single-line list painted is never placed in a two-line item's
/// shorter line, or the other way round.
#[derive(Default)]
pub(super) struct TallRows {
    by_line: BTreeMap<u32, RowCache>,
}

impl TallRows {
    fn at(&mut self, line: u32) -> &mut RowCache {
        self.by_line.entry(line).or_default()
    }

    /// End the frame in every cache; how many pieces they built.
    pub(super) fn finish_frame(&mut self) -> usize {
        self.by_line.values_mut().map(RowCache::finish_frame).sum()
    }

    pub(super) fn clear(&mut self) {
        self.by_line.clear();
    }
}

/// Whether `band`'s rows are painted a grid row tall, as REPO's filter
/// strip's are, so nothing in it is stretched. A strip pulled out to a
/// border stroke is not: its rows share that taller span.
fn is_flat(band: &ListBand, metrics: Metrics, cells: &[Cell], cols: usize) -> bool {
    let pitch = pitch::RowPitch::of(metrics, band, cells, cols);
    !pitch.has_pinned()
        && (pitch.line - metrics.cell.height).abs() < 0.5
        && pitch.rise < 0.5
        && pitch.drop < 0.5
}

/// The cells and content-face columns of `row` that the piece `columns`,
/// inside the flat `band`, is painted from when a view holds it and
/// nothing was drawn over it: the grid's row with the view's own cells in
/// the view's columns, so the fills beside them run on to the borders as
/// the grid's do.
fn viewed(row: &Painted<'_>, band: &ListBand, columns: &Range<usize>) -> Option<Viewed> {
    let x = u16::try_from(columns.start).ok()?;
    if band.is_covered(x, row.y) {
        return None;
    }
    let list = row.lists.iter().find(|list| list.holds(band, columns))?;
    let cells = list.over(row.y, row.cells)?;
    Some((
        cells,
        uncovered(list.content(row.y), band, row.y).into_owned(),
        list.marks(row.y).to_vec(),
    ))
}

impl Painter {
    /// Paint the piece `columns` of `row`, inside `band`, unless the band
    /// is flat and the piece is not drawn from a view (none holds it, or
    /// something was drawn over it): that is painted as any piece of the
    /// grid is. Returns whether it was painted.
    pub(super) fn paint_in_band(
        &mut self,
        brush: &mut Brush<'_>,
        row: &Painted<'_>,
        band: &ListBand,
        (columns, borders): (&Range<usize>, Borders),
    ) -> bool {
        if !is_flat(band, brush.metrics, row.grid, row.cells.len()) {
            self.paint_band_piece(brush, row, band, (columns, borders));
            return true;
        }
        let Some((cells, content, marks)) = viewed(row, band, columns) else {
            return false;
        };
        let viewed = Painted {
            cells: &cells,
            content,
            marks,
            ..*row
        };
        self.paint_piece(brush, (&viewed, &mut None), (columns, borders), None, None);
        true
    }

    /// Paint the piece `columns` of `row`, inside `band`: stretched when
    /// the list drew in its row, else under the stretched rows, cut at
    /// the band's bottom, its fills run on to the lines of the `borders`
    /// beside it; then, where something was drawn over the band, that,
    /// unstretched and in its own faces, on top of the screen's
    /// background, which hides the stretched rows under it. Over the
    /// band's last row it also keeps them off the border below.
    #[allow(clippy::cast_possible_truncation)]
    fn paint_band_piece(
        &mut self,
        brush: &mut Brush<'_>,
        row: &Painted<'_>,
        band: &ListBand,
        (columns, borders): (&Range<usize>, Borders),
    ) {
        let pitch = pitch::RowPitch::of(brush.metrics, band, row.grid, row.cells.len());
        let k = row.y - band.rows.start;
        let pixels = |at: f32| at.round() as i32;
        let band_top = row.top - pixels(f32::from(k) * pitch.grid);
        let x = u16::try_from(columns.start).ok();
        let clip = clip(pitch, band, columns, band_top);
        let (drawn, content, marks) = source(row, band, columns);
        let cells: &[Cell] = &drawn;
        let lines = grid_cells(row, band);
        let bleed = (columns, borders);
        let at = band_top + pixels(pitch.top(k));
        if k < band.shown {
            let mut stretched = Brush {
                text: &mut *brush.text,
                metrics: pitch.metrics(brush.metrics, k),
                palette: brush.palette,
                origin: brush.origin,
                corner: 0,
            };
            let cache = self.tall_rows.at(pitch.key(k));
            let slide = super::text_slide(row.slides, row.y, columns);
            let blanked = slide.map(|slide| super::blank_span(cells, slide));
            let painted = blanked.as_deref().unwrap_or(cells);
            let shown = (&content[..], marks);
            let quads = piece_quads(cache, &mut stretched, painted, columns, shown);
            self.frame.extend_clipped(quads, at, clip.clone());
            self.paint_bleed(&stretched, (painted, &lines), bleed, (at, Some(clip)));
            if let Some(slide) = slide.filter(|slide| columns.start <= usize::from(slide.x)) {
                self.paint_slide(&mut stretched, cells, slide, at);
            }
        } else {
            let shown = (&content[..], marks);
            let quads = piece_quads(&mut self.rows, brush, cells, columns, shown);
            self.frame.extend_clipped(quads, at, clip.clone());
            self.paint_bleed(brush, (cells, &lines), bleed, (at, Some(clip)));
        }
        if x.is_some_and(|x| band.is_covered(x, row.y)) {
            let left = brush.x_at(columns.start).round();
            let width = brush.x_at(columns.end).round() - left;
            let (y, height) = (row.top as f32, brush.metrics.cell.height);
            let bg = brush.palette.bg;
            solid(&mut self.top.under, (left, y, width, height), bg, 0.0);
            let shown = (&row.content[..], &row.marks[..]);
            let quads = piece_quads(&mut self.rows, brush, row.cells, columns, shown);
            self.top.extend_lowered(quads, row.top);
        }
    }
}

/// The window's pixel rows `band`'s rows are cut to, its top at `band_top`:
/// from its block's top to its foot, or to its pinned row. Over column
/// `x` of its last row covered by something drawn over it, they keep off
/// the border below. A band that keeps its pitch cuts what its rows show
/// under its last whole row, but for its side borders
/// ([`pitch::RowPitch::whole_rows_bottom`]): no row is shown in part.
#[allow(clippy::cast_possible_truncation)]
fn clip(
    pitch: pitch::RowPitch<'_>,
    band: &ListBand,
    columns: &Range<usize>,
    band_top: i32,
) -> Range<i32> {
    let pixels = |at: f32| at.round() as i32;
    let x = u16::try_from(columns.start).ok();
    let foot = band.rows.end.saturating_sub(1);
    let mut bottom = if pitch.has_pinned() {
        pitch.pinned_top()
    } else if x.is_some_and(|x| band.is_covered(x, foot)) {
        f32::from(band.rows.end - band.rows.start) * pitch.grid
    } else {
        f32::from(band.rows.end - band.rows.start) * pitch.grid + pitch.drop
    };
    let edge = columns.len() == 1
        && (columns.start == usize::from(band.columns.start)
            || columns.end == usize::from(band.columns.end));
    if let Some(whole) = pitch.whole_rows_bottom().filter(|_| !edge) {
        bottom = bottom.min(whole);
    }
    (band_top - pixels(pitch.rise))..(band_top + pixels(bottom))
}

/// The quads of the piece `columns` of a row of `cells`, kept in `cache`
/// and painted with `brush` the first time, with no prose. `content` is
/// the row's content-face columns.
fn piece_quads<'c>(
    cache: &'c mut RowCache,
    brush: &mut Brush<'_>,
    cells: &[Cell],
    columns: &Range<usize>,
    (content, marks): (&[Range<usize>], &[CellRun]),
) -> &'c Layers {
    cache.row(
        columns.start,
        &cells[columns.clone()],
        None,
        (content, marks),
        |out| {
            let looks = brush.marked_looks(cells, marks);
            let row = Row {
                cells,
                looks: &looks,
            };
            brush.piece(out, &row, columns.clone(), None, content);
        },
    )
}

/// The grid cell drawn at `cell` once `bands` are stretched: `cell` is
/// where the point is on the plain grid, `offset` how far below the top
/// of the grid's first row the point is, in pixels. Outside a band, or
/// on what was drawn over one, it is `cell` itself.
pub fn cell_in_bands(
    bands: &[ListBand],
    metrics: Metrics,
    cells: &[Cell],
    cols: usize,
    cell: Position,
    offset: f32,
) -> Position {
    let Some(band) = bands
        .iter()
        .find(|band| holds(band, metrics, cells, cols, cell))
    else {
        return cell;
    };
    let pitch = pitch::RowPitch::of(metrics, band, cells, cols);
    let grid_top = f32::from(band.rows.start) * pitch.grid;
    let into = offset - (grid_top - pitch.rise);
    if into < 0.0 {
        return cell;
    }
    if pitch.has_pinned() && into >= pitch.pinned_top() + pitch.rise {
        return Position::new(cell.x, band.rows.end);
    }
    let row = pitch.row_at(into);
    let last = band.rows.end.saturating_sub(1);
    Position::new(cell.x, (band.rows.start + row).min(last))
}

/// Where `band`'s row `k` is painted: its top and the next row's, in
/// pixels below the top of the band's first grid row, `cells` being the
/// grid, `cols` wide. The inverse of [`cell_in_bands`], for tests that
/// point at a row where it is painted.
#[cfg(test)]
pub(crate) fn band_row_span(
    band: &ListBand,
    metrics: Metrics,
    (cells, cols): (&[Cell], usize),
    k: u16,
) -> (f32, f32) {
    let pitch = pitch::RowPitch::of(metrics, band, cells, cols);
    (pitch.top(k), pitch.top(k + 1))
}

/// Whether `cell` is in `band` once the band reaches into the border
/// strokes at its ends, and nothing was drawn over that spot.
fn holds(band: &ListBand, metrics: Metrics, cells: &[Cell], cols: usize, cell: Position) -> bool {
    if !band.columns.contains(&cell.x) {
        return false;
    }
    let pitch = pitch::RowPitch::of(metrics, band, cells, cols);
    let kept = band.kept_rows();
    let in_body = kept.contains(&cell.y);
    let in_rise = pitch.rise > 0.0 && cell.y + 1 == kept.start;
    let in_drop = pitch.drop > 0.0 && cell.y == kept.end;
    if !(in_body || in_rise || in_drop) {
        return false;
    }
    let y = if in_body {
        cell.y
    } else if in_rise {
        kept.start
    } else {
        kept.end.saturating_sub(1)
    };
    !band.is_covered(cell.x, y)
}

#[cfg(test)]
mod tests;
