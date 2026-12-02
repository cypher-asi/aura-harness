// Cell coordinates become pixel positions.
#![allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]

//! A list opening or closing under its fold chevron.
//!
//! The terminal UI draws the list at its new length in the same frame the
//! chevron flips, so its rows, and the edges of the boxes around it, would
//! jump. Instead, while the chevron turns, every row the frame before the
//! click and this one both have is drawn part way from where it was to
//! where it is, so the boxes grow or shrink with the list. The rows only
//! one of them has fill the gap that opens or closes between their
//! neighbours: a row coming in is cut to the gap as it opens, and a row
//! going out, kept from the frame before the click, to the gap as it
//! closes.

use super::{bands, View};
use crate::geom::{Point, Rectangle};
use crate::scene::Quad;
use crate::shapes::{self, Side};
use crate::tab_bar;
use std::ops::Range;
use std::time::Duration;

/// How long a chevron takes to turn, and a list or the native chat's group
/// of steps to open or close.
pub(crate) const TURN: Duration = Duration::from_millis(150);

/// How far along a turn is `since` it started, 0 to 1, easing out.
pub(crate) fn eased(since: Duration) -> f32 {
    let t = since.as_secs_f32() / TURN.as_secs_f32();
    1.0 - (1.0 - t.min(1.0)).powi(3)
}

/// A list part way between its length before the click and its length now.
#[derive(Clone)]
pub struct Fold<'a> {
    /// Grid columns that move, the panel's borders included
    pub columns: Range<usize>,
    /// Grid rows that move
    pub rows: Range<u16>,
    /// For each of `rows`, the row it was drawn on before the click, when
    /// it was drawn then
    pub was: &'a [Option<u16>],
    /// The quads of the rows drawn before the click that are not drawn
    /// now, each with the row it was on
    pub gone: &'a [(u16, Quad)],
    /// How far along it is: 0 as before the click, 1 as now
    pub at: f32,
}

/// Draw `quads`, just painted for `view`, `fold.at` of the way from the
/// frame before the click to this one.
pub(super) fn apply(quads: &mut Vec<Quad>, view: &View<'_>, fold: &Fold<'_>) {
    let Some(lines) = Lines::new(view, &fold.columns, fold.rows.clone()) else {
        return;
    };
    let morph = Morph::new(&lines, fold);
    let mut kept = Vec::with_capacity(quads.len() + fold.gone.len());
    for quad in quads.drain(..) {
        match lines.row_of(quad) {
            Some(row) => kept.extend(morph.now(row).and_then(|place| place.put(quad))),
            None => kept.push(quad),
        }
    }
    for &(row, quad) in fold.gone {
        kept.extend(morph.before(row).and_then(|place| place.put(quad)));
    }
    *quads = kept;
}

/// The quads of `quads`, painted for `view`, that are part of the rows of
/// `rows` that `keep` holds, inside `columns`, each with its row.
pub(crate) fn rows_of(
    quads: &[Quad],
    view: &View<'_>,
    columns: &Range<usize>,
    rows: Range<u16>,
    keep: impl Fn(u16) -> bool,
) -> Vec<(u16, Quad)> {
    let Some(lines) = Lines::new(view, columns, rows) else {
        return Vec::new();
    };
    quads
        .iter()
        .filter_map(|&quad| {
            let row = lines.row_of(quad)?;
            keep(row).then_some((row, quad))
        })
        .collect()
}

/// Where a row is drawn this frame: `dy` pixels lower, or higher when it
/// is negative, and cut to the pixel rows `clip` when it fills a gap.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    dy: i32,
    clip: Option<(i32, i32)>,
}

impl Place {
    fn put(self, quad: Quad) -> Option<Quad> {
        let moved = if self.dy == 0 {
            quad
        } else {
            quad.lowered(self.dy)
        };
        match self.clip {
            Some((top, bottom)) => moved.clipped(top, bottom),
            None => Some(moved),
        }
    }
}

/// Where each row is drawn this frame, `None` for one that is not.
struct Morph {
    start: u16,
    /// The rows of this frame
    now: Vec<Option<Place>>,
    /// The rows of the frame before the click; one this frame has too is
    /// drawn from this frame
    before: Vec<Option<Place>>,
}

impl Morph {
    fn new(lines: &Lines, fold: &Fold<'_>) -> Self {
        let len = lines.len();
        let mut now = vec![None; len];
        let mut before = vec![None; len];
        let ahead = 1.0 - fold.at.clamp(0.0, 1.0);
        let shift = |(was, is): (usize, usize)| {
            ((lines.top(was) - lines.top(is)) as f32 * ahead).round() as i32
        };
        let pairs = pairs(fold, lines);
        for &(was, is) in &pairs {
            now[is] = Some(Place {
                dy: shift((was, is)),
                clip: None,
            });
        }
        let mut upper: Option<(usize, usize)> = None;
        for lower in pairs.iter().copied().map(Some).chain([None]) {
            let rows_now = upper.map_or(0, |(_, is)| is + 1)..lower.map_or(len, |(_, is)| is);
            let rows_then = upper.map_or(0, |(was, _)| was + 1)..lower.map_or(len, |(was, _)| was);
            let top = upper.map_or(lines.top(0), |pair| lines.top(pair.1 + 1) + shift(pair));
            let bottom = lower
                .map_or(lines.top(len), |pair| lines.top(pair.1) + shift(pair))
                .max(top);
            let clip = Some((top, bottom));
            if rows_now.len() >= rows_then.len() {
                let dy = upper.or(lower).map_or(0, shift);
                for is in rows_now {
                    now[is] = Some(Place { dy, clip });
                }
            } else {
                let dy = match (upper, lower) {
                    (Some((was, _)), _) => top - lines.top(was + 1),
                    (None, Some((was, _))) => bottom - lines.top(was),
                    (None, None) => 0,
                };
                for was in rows_then {
                    before[was] = Some(Place { dy, clip });
                }
            }
            upper = lower;
        }
        Self {
            start: lines.start,
            now,
            before,
        }
    }

    /// Where this frame's row `row` is drawn.
    fn now(&self, row: u16) -> Option<Place> {
        *self.now.get(usize::from(row.checked_sub(self.start)?))?
    }

    /// Where the row `row` of the frame before the click is drawn.
    fn before(&self, row: u16) -> Option<Place> {
        *self.before.get(usize::from(row.checked_sub(self.start)?))?
    }
}

/// The rows both frames have, as (before, now) indices into the moving
/// rows, in order down both. One of the blank rows a stretched list
/// leaves under its drawn ones has no height, and is the same row only as
/// another of them, not as a blank row drawn between the list's groups.
fn pairs(fold: &Fold<'_>, lines: &Lines) -> Vec<(usize, usize)> {
    let len = lines.len();
    let hidden = |index: usize| lines.top(index + 1) == lines.top(index);
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for (is, was) in fold.was.iter().enumerate().take(len) {
        let Some(was) = was.and_then(|was| was.checked_sub(fold.rows.start)) else {
            continue;
        };
        let was = usize::from(was);
        if was < len
            && hidden(was) == hidden(is)
            && pairs.last().is_none_or(|&(last, _)| was > last)
        {
            pairs.push((was, is));
        }
    }
    pairs
}

/// Where the moving rows are painted.
struct Lines {
    start: u16,
    /// The top of each moving row, then the bottom of the last, in window
    /// pixels
    tops: Vec<i32>,
    /// The window's pixel columns the moving columns span
    left: i32,
    right: i32,
    /// The pixel columns of the upright lines down the two border
    /// columns, light or heavy
    borders: [Range<i32>; 2],
    /// The top of the grid's first row, and a grid row's height
    origin: i32,
    cell: i32,
    /// The tallest quad that is part of a row. A taller one, a scrollbar
    /// or an image, stays where it is.
    max_h: u32,
}

impl Lines {
    fn new(view: &View<'_>, columns: &Range<usize>, rows: Range<u16>) -> Option<Self> {
        if rows.is_empty() || columns.is_empty() {
            return None;
        }
        let metrics = view.metrics;
        let (origin_x, origin) = grid_origin(view);
        let x = u16::try_from(columns.start).ok()?;
        let grid = (view.cells, usize::from(view.cols));
        let mut tops: Vec<i32> = Vec::with_capacity(rows.len() + 1);
        for y in rows.start..=rows.end {
            let top = origin + bands::row_top(view.bands, metrics, grid, x, y);
            tops.push(tops.last().map_or(top, |&last| top.max(last)));
        }
        let cell = (metrics.cell.height as i32).max(1);
        let tallest = tops.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(cell);
        let x_at = |column: usize| origin_x + column as f32 * metrics.cell.width;
        let line = |column: usize| {
            let at = Point::new(x_at(column), 0.0);
            let cell = Rectangle::new(at, metrics.cell);
            let span = |c| shapes::upright_line(c, cell, Side::Left).unwrap_or_default();
            let ((x0, x1), (heavy0, heavy1)) = (span('│'), span('┃'));
            x0.min(heavy0) as i32..x1.max(heavy1) as i32
        };
        Some(Self {
            start: rows.start,
            tops,
            left: x_at(columns.start).round() as i32,
            right: x_at(columns.end).round() as i32,
            borders: [line(columns.start), line(columns.end.saturating_sub(1))],
            origin,
            cell,
            max_h: u32::try_from(tallest + cell / 2 + 8).unwrap_or(u32::MAX),
        })
    }

    /// How many rows move.
    fn len(&self) -> usize {
        self.tops.len() - 1
    }

    /// The top of the moving row `index`, or the bottom of the last.
    fn top(&self, index: usize) -> i32 {
        self.tops[index.min(self.len())]
    }

    /// The moving row `quad` is part of: the one its middle is in. A quad
    /// outside the moving rows and columns, as a border under or over them
    /// is, one that runs the length of the panel, or an upright stroke of a
    /// side border, is part of none. A side border is drawn a grid row at a
    /// time, which a list's taller rows do not line up with, so its line
    /// and a scrollbar on it stay where they are, and only the arms of a
    /// box edge meeting it move with their row.
    fn row_of(&self, quad: Quad) -> Option<u16> {
        if quad.w == 0 || quad.h == 0 || quad.h > self.max_h {
            return None;
        }
        let cx = quad.x.saturating_add_unsigned(quad.w / 2);
        if cx < self.left || cx >= self.right {
            return None;
        }
        let span = quad.x..quad.x.saturating_add_unsigned(quad.w);
        let on_line = |line: &Range<i32>| line.start <= span.start && span.end <= line.end;
        if quad.h > quad.w && self.borders.iter().any(on_line) {
            return None;
        }
        let cy = quad.y.saturating_add_unsigned(quad.h / 2);
        let grid_row = (cy - self.origin).div_euclid(self.cell);
        let first = i32::from(self.start);
        let end = first.saturating_add(i32::try_from(self.len()).unwrap_or(i32::MAX));
        if !(first..end).contains(&grid_row) {
            return None;
        }
        let index = self.tops.partition_point(|&top| top <= cy);
        let index = index.saturating_sub(1).min(self.len() - 1);
        u16::try_from(index).ok().map(|index| self.start + index)
    }
}

/// The window's x of the grid's left edge, and the y of its first row.
fn grid_origin(view: &View<'_>) -> (f32, i32) {
    let metrics = view.metrics;
    let bar = tab_bar::height(&metrics);
    let area = crate::geom::Size::new(view.size.width, (view.size.height - bar).max(0.0));
    let origin = metrics.origin(area, view.cols);
    (origin.x, (bar + origin.y) as i32)
}

#[cfg(test)]
#[path = "fold_tests.rs"]
mod tests;
