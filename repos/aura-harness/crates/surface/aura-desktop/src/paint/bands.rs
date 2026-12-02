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
//! painted where the grid has it, at a cell's height, over everything
//! else, and the stretched rows come from the band's own copy of its
//! cells, so the menu is not stretched under itself. The pointer is
//! mapped back the same way ([`cell_in_bands`]).
//!
//! A side panel's list the desktop draws from its view
//! ([`super::panels`]) gives the band its rows and their content-face
//! columns instead of the grid.
//!
//! A flat band, a document's, has rows a grid row tall: nothing in it is
//! stretched, so it is painted as the grid's rows are, from its view's
//! cells where nothing was drawn over them, and from the grid's where
//! something was.

// Cell coordinates become pixel positions.
#![allow(clippy::cast_precision_loss)]

mod pitch;

use super::bleed::Borders;
use super::brush::{Brush, Row};
use super::{Painted, Painter};
use crate::geom::Color;
use crate::grid::Metrics;
use crate::scene::{Layers, RowCache};
use aura_ui_terminal::ListBand;
use ratatui::buffer::Cell;
use ratatui::layout::Position;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;

/// Corner radius of a tall list row's background, in pixels. A corner
/// that meets the panel's border, or the same fill on the next row of
/// the item, stays square: rounding it leaves the screen background
/// showing as a dark dot beside a selected or hovered row.
const ROW_CORNER: u8 = 6;

/// Add to `cuts` the edges of the bands crossing screen row `y` and of
/// the spans drawn over them, so each piece is inside a band or out of
/// it, and covered or not.
pub(super) fn cut_bands(cuts: &mut Vec<usize>, bands: &[ListBand], y: u16, len: usize) {
    let before = cuts.len();
    for band in bands.iter().filter(|band| band.rows.contains(&y)) {
        cuts.extend([
            usize::from(band.columns.start),
            usize::from(band.columns.end),
        ]);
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

/// The cells the piece `columns` of `row`, inside `band`, is painted
/// from, and the row's content-face columns: the list's own row where the
/// desktop draws the list from its view, else the grid's, with the band's
/// copy of what the panels drew where something was drawn over it.
fn source<'r>(
    row: &'r Painted<'_>,
    band: &ListBand,
    columns: &Range<usize>,
) -> (Cow<'r, [Cell]>, Cow<'r, [Range<usize>]>) {
    let drawn = row
        .lists
        .iter()
        .filter(|list| list.holds(band, columns))
        .find_map(|list| Some((list.row(row.y, row.cells.len())?, list.content(row.y))));
    if let Some((cells, content)) = drawn {
        return (Cow::Borrowed(cells), uncovered(content, band, row.y));
    }
    (grid_cells(row, band), Cow::Borrowed(&row.content[..]))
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

/// Whether `band`'s rows are painted a grid row tall, as a document's
/// are, so nothing in it is stretched. A document pulled out to a border
/// stroke is not: its rows share that taller span.
fn is_flat(band: &ListBand, metrics: Metrics, cells: &[Cell], cols: usize) -> bool {
    let pitch = pitch::RowPitch::of(metrics, band, cells, cols);
    (pitch.line - metrics.cell.height).abs() < 0.5 && pitch.rise < 0.5 && pitch.drop < 0.5
}

/// The cells and content-face columns of `row` that the piece `columns`,
/// inside the flat `band`, is painted from when a view holds it and
/// nothing was drawn over it: the grid's row with the view's own cells in
/// the view's columns, so the fills beside them run on to the borders as
/// the grid's do.
fn viewed(
    row: &Painted<'_>,
    band: &ListBand,
    columns: &Range<usize>,
) -> Option<(Vec<Cell>, Vec<Range<usize>>)> {
    let x = u16::try_from(columns.start).ok()?;
    if band.is_covered(x, row.y) {
        return None;
    }
    let list = row.lists.iter().find(|list| list.holds(band, columns))?;
    let cells = list.over(row.y, row.cells)?;
    Some((
        cells,
        uncovered(list.content(row.y), band, row.y).into_owned(),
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
        let Some((cells, content)) = viewed(row, band, columns) else {
            return false;
        };
        let viewed = Painted {
            cells: &cells,
            content,
            ..*row
        };
        self.paint_piece(brush, (&viewed, &mut None), (columns, borders), None, None);
        true
    }

    /// Paint the piece `columns` of `row`, inside `band`: stretched when
    /// the list drew in its row, else under the stretched rows, cut at
    /// the band's bottom, its fills run on to the lines of the `borders`
    /// beside it; then, where something was drawn over the band, that,
    /// unstretched, on top.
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
        let rows = f32::from(band.rows.end - band.rows.start);
        let clip =
            (band_top - pixels(pitch.rise))..(band_top + pixels(rows * pitch.grid + pitch.drop));
        let (drawn, content) = source(row, band, columns);
        let cells: &[Cell] = &drawn;
        let lines = grid_cells(row, band);
        let bleed = (columns, borders);
        let at = band_top + pixels(pitch.top(k));
        if k < band.shown {
            let ends = row_ends(brush, row, band, borders);
            let mut stretched = Brush {
                text: &mut *brush.text,
                metrics: pitch.metrics(brush.metrics, k),
                palette: brush.palette,
                origin: brush.origin,
                corner: ROW_CORNER,
                above: &ends.above,
                below: &ends.below,
                square_left: ends.square_left,
                square_right: ends.square_right,
            };
            let cache = self.tall_rows.at(pitch.key(k));
            let slide = super::text_slide(row.slides, row.y, columns);
            let blanked = slide.map(|slide| super::blank_span(cells, slide));
            let painted = blanked.as_deref().unwrap_or(cells);
            let stamp = stretched.fill_stamp(columns);
            let quads = piece_quads(cache, &mut stretched, painted, columns, &content, stamp);
            self.frame.extend_clipped(quads, at, clip.clone());
            self.paint_bleed(&stretched, (painted, &lines), bleed, (at, Some(clip)));
            if let Some(slide) = slide.filter(|slide| columns.start <= usize::from(slide.x)) {
                self.paint_slide(&mut stretched, cells, slide, at);
            }
        } else {
            let quads = piece_quads(&mut self.rows, brush, cells, columns, &content, 0);
            self.frame.extend_clipped(quads, at, clip.clone());
            self.paint_bleed(brush, (cells, &lines), bleed, (at, Some(clip)));
        }
        if u16::try_from(columns.start).is_ok_and(|x| band.is_covered(x, row.y)) {
            let quads = piece_quads(&mut self.rows, brush, row.cells, columns, &[], 0);
            self.top.extend_lowered(quads, row.top);
        }
    }

    /// Paint the piece `columns` of a pinned row — the row a list band
    /// ends on, with a horizontal border under it — half a cell taller,
    /// so it meets that stroke. Returns whether this piece is one.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(super) fn paint_pinned(
        &mut self,
        brush: &mut Brush<'_>,
        row: &Painted<'_>,
        columns: &Range<usize>,
        borders: Borders,
    ) -> bool {
        let Some(x) = u16::try_from(columns.start).ok() else {
            return false;
        };
        let ends = row.bands.iter().any(|band| {
            band.rows.end == row.y
                && usize::from(band.columns.start) <= columns.start
                && columns.end <= usize::from(band.columns.end)
        });
        let cols = row.cells.len();
        if !ends
            || pitch::hbar(row.grid, cols, row.y, x)
            || !pitch::hbar(row.grid, cols, row.y.saturating_add(1), x)
        {
            return false;
        }
        let line = brush.metrics.cell.height * 1.5;
        let mut stretched = Brush {
            text: &mut *brush.text,
            metrics: Metrics {
                cell: crate::geom::Size::new(brush.metrics.cell.width, line),
                ..brush.metrics
            },
            palette: brush.palette,
            origin: brush.origin,
            corner: 0,
            above: &[],
            below: &[],
            square_left: borders.square_left(),
            square_right: borders.square_right(),
        };
        let key = (line * 64.0).round() as u32;
        let cache = self.tall_rows.at(key);
        let quads = piece_quads(cache, &mut stretched, row.cells, columns, &row.content, 0);
        self.frame.extend_lowered(quads, row.top);
        self.paint_bleed(
            &stretched,
            (row.cells, row.cells),
            (columns, borders),
            (row.top, None),
        );
        true
    }
}

/// The fills of the rows around `row` in `band`, and whether its piece
/// meets a panel border. A corner against either stays square.
fn row_ends(brush: &Brush<'_>, row: &Painted<'_>, band: &ListBand, borders: Borders) -> RowEnds {
    RowEnds {
        above: fills_of(brush, beside(row, band, row.y.wrapping_sub(1))),
        below: fills_of(brush, beside(row, band, row.y.saturating_add(1))),
        square_left: borders.square_left(),
        square_right: borders.square_right(),
    }
}

/// The cells of screen row `y` in `band`, from the list's view when it
/// has them and from the grid otherwise. `None` outside the drawn rows.
fn beside<'a>(row: &'a Painted<'a>, band: &ListBand, y: u16) -> Option<&'a [Cell]> {
    let k = y.checked_sub(band.rows.start)?;
    if k >= band.shown {
        return None;
    }
    if let Some(cells) = row
        .lists
        .iter()
        .find_map(|list| list.row(y, row.cells.len()))
    {
        return Some(cells);
    }
    let width = row.cells.len();
    let start = usize::from(y).checked_mul(width)?;
    row.grid.get(start..start + width)
}

/// The background of each cell of `cells`.
fn fills_of(brush: &Brush<'_>, cells: Option<&[Cell]>) -> Vec<Color> {
    cells
        .map(|cells| brush.looks(cells).iter().map(|look| look.bg).collect())
        .unwrap_or_default()
}

/// Backgrounds of the rows around the one being painted.
struct RowEnds {
    above: Vec<Color>,
    below: Vec<Color>,
    square_left: bool,
    square_right: bool,
}

/// The quads of the piece `columns` of a row of `cells`, kept in `cache`
/// and painted with `brush` the first time, with no prose. `content` is
/// the row's content-face columns.
fn piece_quads<'c>(
    cache: &'c mut RowCache,
    brush: &mut Brush<'_>,
    cells: &[Cell],
    columns: &Range<usize>,
    content: &[Range<usize>],
    stamp: u64,
) -> &'c Layers {
    cache.stamped(
        columns.start,
        &cells[columns.clone()],
        None,
        content,
        stamp,
        |out| {
            let looks = brush.looks(cells);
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
    let row = pitch.row_at(into);
    let last = band.rows.end.saturating_sub(1);
    Position::new(cell.x, (band.rows.start + row).min(last))
}

/// Whether `cell` is in `band` once the band reaches into the border
/// strokes at its ends, and nothing was drawn over that spot.
fn holds(band: &ListBand, metrics: Metrics, cells: &[Cell], cols: usize, cell: Position) -> bool {
    if !band.columns.contains(&cell.x) {
        return false;
    }
    let pitch = pitch::RowPitch::of(metrics, band, cells, cols);
    let in_body = band.rows.contains(&cell.y);
    let in_rise = pitch.rise > 0.0 && cell.y + 1 == band.rows.start;
    let in_drop = pitch.drop > 0.0 && cell.y == band.rows.end;
    if !(in_body || in_rise || in_drop) {
        return false;
    }
    let y = if in_body {
        cell.y
    } else if in_rise {
        band.rows.start
    } else {
        band.rows.end.saturating_sub(1)
    };
    !band.is_covered(cell.x, y)
}

#[cfg(test)]
mod tests;
