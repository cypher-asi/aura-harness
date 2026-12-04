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
//! closes. Rows move from where the frame before the click painted them
//! ([`Fold::was_tops`]), not from where this frame would put them: a list
//! whose rows change height with it, as a band does when headings come
//! or go, starts from exactly what was on screen.
//!
//! The native chat is painted by the window, not in these rows: its
//! bottom edge rides on the row under its body instead, as far as
//! [`row_shift`] says that row is drawn from where it is now
//! (`chat::paint::ride`).

use super::{bands, View};
use crate::geom::{Point, Rectangle};
use crate::scene::Quad;
use crate::shapes::{self, Side};
use crate::tab_bar;
use std::ops::Range;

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
    /// Where the frame before the click painted `rows`: each one's top,
    /// then the bottom of the last, in window pixels ([`row_tops`]).
    /// Empty, they are taken as this frame's.
    pub was_tops: &'a [i32],
    /// How far along it is: 0 as before the click, 1 as now
    pub at: f32,
    /// The motion it runs on, which tells one fold from the next
    pub motion: aura_ui::design::FoldMotion,
}

/// Draw `quads`, just painted for `view`, `fold.at` of the way from the
/// frame before the click to this one.
pub(super) fn apply(quads: &mut Vec<Quad>, view: &View<'_>, fold: &Fold<'_>) {
    let Some(lines) = Lines::new(view, &fold.columns, fold.rows.clone()) else {
        return;
    };
    let rows: Vec<Option<u16>> = quads.iter().map(|&quad| lines.row_of(quad)).collect();
    let ink = Ink::new(&lines, &rows, fold);
    let morph = Morph::new(&lines, fold, &ink);
    let mut kept = Vec::with_capacity(quads.len() + fold.gone.len());
    for (quad, row) in quads.drain(..).zip(rows) {
        match row {
            Some(row) => kept.extend(morph.now(row).and_then(|place| place.put(quad))),
            None => kept.push(quad),
        }
    }
    for &(row, quad) in fold.gone {
        kept.extend(morph.before(row).and_then(|place| place.put(quad)));
    }
    *quads = kept;
}

/// Which moving rows have anything painted on them, this frame and the
/// frame before the click: a blank row takes no room in a gap.
struct Ink {
    now: Vec<bool>,
    then: Vec<bool>,
}

impl Ink {
    /// `rows` is the moving row of each of this frame's quads.
    fn new(lines: &Lines, rows: &[Option<u16>], fold: &Fold<'_>) -> Self {
        let len = lines.len();
        let mark = |rows: &mut dyn Iterator<Item = u16>| {
            let mut inked = vec![false; len];
            for row in rows {
                if let Some(at) = row.checked_sub(lines.start).map(usize::from) {
                    if let Some(inked) = inked.get_mut(at) {
                        *inked = true;
                    }
                }
            }
            inked
        };
        Self {
            now: mark(&mut rows.iter().flatten().copied()),
            then: mark(&mut fold.gone.iter().map(|&(row, _)| row)),
        }
    }

    /// The pixels from the first inked row of `range` to the bottom of
    /// the last, its rows' tops given by `top`; 0 when none is inked.
    fn span(inked: &[bool], range: &Range<usize>, top: impl Fn(usize) -> i32) -> i32 {
        let ink = |index: &usize| inked.get(*index).copied().unwrap_or(false);
        let first = range.clone().find(ink);
        let last = range.clone().rev().find(ink);
        match first.zip(last) {
            Some((first, last)) => top(last + 1) - top(first),
            None => 0,
        }
    }

    fn any(inked: &[bool], range: &Range<usize>) -> bool {
        range
            .clone()
            .any(|index| inked.get(index).copied().unwrap_or(false))
    }
}

/// How many pixels lower than this frame puts it `fold` draws grid row
/// `at.y`, as its quads are moved: `None` when the row is outside the
/// fold's rows or `at.x` outside its columns, or the row is not one both
/// frames have.
pub(crate) fn row_shift(
    view: &View<'_>,
    fold: &Fold<'_>,
    at: ratatui::layout::Position,
) -> Option<i32> {
    if !fold.columns.contains(&usize::from(at.x)) || !fold.rows.contains(&at.y) {
        return None;
    }
    let lines = Lines::new(view, &fold.columns, fold.rows.clone())?;
    let old = Before::new(fold.was_tops, &lines);
    let index = usize::from(at.y - fold.rows.start);
    let pair = (pairs(fold, &lines, &old).into_iter()).find(|&(_, is)| is == index)?;
    let shifts = Shifts {
        lines: &lines,
        old: &old,
        ahead: 1.0 - fold.at.clamp(0.0, 1.0),
    };
    Some(shifts.of(pair))
}

/// Where `view` paints `rows` inside `columns`: each one's top, then the
/// bottom of the last, in window pixels; empty when nothing moves there.
pub(crate) fn row_tops(view: &View<'_>, columns: &Range<usize>, rows: Range<u16>) -> Vec<i32> {
    Lines::new(view, columns, rows).map_or_else(Vec::new, |lines| lines.tops)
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

/// A row both frames have, as (before, now) indices into the moving rows,
/// when there is one.
type Pair = Option<(usize, usize)>;

/// How far a row both frames have is moved: by its middle, since what is
/// painted in it is centred in it and the row may be another height than
/// it was, `ahead` of the way back to where it was.
struct Shifts<'a> {
    lines: &'a Lines,
    old: &'a Before<'a>,
    ahead: f32,
}

impl Shifts<'_> {
    fn of(&self, (was, is): (usize, usize)) -> i32 {
        ((self.old.middle(was) - self.lines.middle(is)) * self.ahead).round() as i32
    }

    /// A row's edge `ahead` of the way back from `now` to `was`.
    fn edge(&self, was: i32, now: i32) -> i32 {
        now + ((was - now) as f32 * self.ahead).round() as i32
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
    fn new(lines: &Lines, fold: &Fold<'_>, ink: &Ink) -> Self {
        let old = Before::new(fold.was_tops, lines);
        let ahead = 1.0 - fold.at.clamp(0.0, 1.0);
        let pairs = pairs(fold, lines, &old);
        let mut morph = Self {
            start: lines.start,
            now: vec![None; lines.len()],
            before: vec![None; lines.len()],
        };
        let shifts = Shifts {
            lines,
            old: &old,
            ahead,
        };
        for &pair in &pairs {
            morph.now[pair.1] = Some(Place {
                dy: shifts.of(pair),
                clip: None,
            });
        }
        let mut upper: Option<(usize, usize)> = None;
        for lower in pairs.iter().copied().map(Some).chain([None]) {
            morph.fill_gap(&shifts, ink, (upper, lower));
            upper = lower;
        }
        morph
    }

    /// Place the rows between the paired rows `upper` and `lower`, the
    /// ones of this frame or the ones of the frame before the click, in
    /// the gap between those two as they are drawn now. With nothing paired
    /// on one side, the gap grows or shrinks between the heights of what
    /// is painted in it before the click and now.
    fn fill_gap(&mut self, shifts: &Shifts<'_>, ink: &Ink, (upper, lower): (Pair, Pair)) {
        let (lines, old) = (shifts.lines, shifts.old);
        let len = lines.len();
        let rows_now = upper.map_or(0, |(_, is)| is + 1)..lower.map_or(len, |(_, is)| is);
        let rows_then = upper.map_or(0, |(was, _)| was + 1)..lower.map_or(len, |(was, _)| was);
        let h_now = Ink::span(&ink.now, &rows_now, |index| lines.top(index));
        let h_then = Ink::span(&ink.then, &rows_then, |index| old.top(index));
        let height = (h_now as f32 + (h_then - h_now) as f32 * shifts.ahead).round() as i32;
        // Where the paired row over the gap ends, and the one under it
        // starts, part way from where they were painted to where they are.
        let below = |(was, is): (usize, usize)| shifts.edge(old.top(was + 1), lines.top(is + 1));
        let above = |(was, is): (usize, usize)| shifts.edge(old.top(was), lines.top(is));
        let (top, bottom) = match (upper, lower) {
            (Some(up), Some(low)) => (below(up), above(low)),
            (Some(up), None) => (below(up), (below(up) + height).min(lines.top(len))),
            (None, Some(low)) => ((above(low) - height).max(lines.top(0)), above(low)),
            (None, None) => (lines.top(0), lines.top(len)),
        };
        let bottom = bottom.max(top);
        let clip = Some((top, bottom));
        let (ink_now, ink_then) = (
            Ink::any(&ink.now, &rows_now),
            Ink::any(&ink.then, &rows_then),
        );
        // The rows with something painted fill the gap; of two that both
        // have, the one with more rows.
        let draw_now = !ink_then || (ink_now && rows_now.len() >= rows_then.len());
        if draw_now {
            let dy = upper.or(lower).map_or(0, |pair| shifts.of(pair));
            for is in rows_now {
                self.now[is] = Some(Place { dy, clip });
            }
        } else {
            let dy = match (upper, lower) {
                (Some((was, _)), _) => top - old.top(was + 1),
                (None, Some((was, _))) => bottom - old.top(was),
                (None, None) => 0,
            };
            for was in rows_then {
                self.before[was] = Some(Place { dy, clip });
            }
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
fn pairs(fold: &Fold<'_>, lines: &Lines, old: &Before<'_>) -> Vec<(usize, usize)> {
    let len = lines.len();
    let hidden = |index: usize| lines.top(index + 1) == lines.top(index);
    let hidden_before = |index: usize| old.top(index + 1) == old.top(index);
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for (is, was) in fold.was.iter().enumerate().take(len) {
        let Some(was) = was.and_then(|was| was.checked_sub(fold.rows.start)) else {
            continue;
        };
        let was = usize::from(was);
        if was < len
            && hidden_before(was) == hidden(is)
            && pairs.last().is_none_or(|&(last, _)| was > last)
        {
            pairs.push((was, is));
        }
    }
    pairs
}

/// Where the frame before the click painted the moving rows: its own
/// tops when it has as many as this frame, else this frame's.
struct Before<'a> {
    tops: &'a [i32],
    now: &'a Lines,
}

impl<'a> Before<'a> {
    fn new(tops: &'a [i32], now: &'a Lines) -> Self {
        let tops = if tops.len() == now.tops.len() {
            tops
        } else {
            &[]
        };
        Self { tops, now }
    }

    /// The top of the moving row `index` before the click, or the bottom
    /// of the last.
    fn top(&self, index: usize) -> i32 {
        match self.tops.get(index.min(self.now.len())) {
            Some(&top) => top,
            None => self.now.top(index),
        }
    }
    /// The middle of the moving row `index` before the click.
    fn middle(&self, index: usize) -> f32 {
        (self.top(index) + self.top(index + 1)) as f32 / 2.0
    }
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

    /// The middle of the moving row `index`.
    fn middle(&self, index: usize) -> f32 {
        (self.top(index) + self.top(index + 1)) as f32 / 2.0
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
