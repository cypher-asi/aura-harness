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
//! closes. A gap both frames paint rows in, as a section of a list longer
//! than its panel leaves, draws both, stacked: the collapsible's rows,
//! then what comes after them, so neither appears or goes in one frame
//! (`morph`, [`Fold::opens`]). Rows move from where the frame before the
//! click painted them ([`Fold::was_tops`]), not from where this frame
//! would put them: a list whose rows change height with it, as a band
//! does when headings come or go, starts from exactly what was on screen.
//!
//! The native chat is painted by the window, not in these rows: its
//! bottom edge rides on the row under its body instead, as far as
//! [`row_shift`] says that row is drawn from where it is now
//! (`chat::paint::ride`).

mod morph;

use super::columns::{grid_origin, row_top, PanelColumns};
use super::View;
use crate::scene::Quad;
use morph::{Morph, Place, Shifts};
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
    /// The grid row a notice under `rows` starts on: nothing moving is
    /// painted from its top down, so it stays as it is
    pub notice: Option<u16>,
    /// Whether the list opens: the rows only this frame has under a row
    /// both frames have are what the collapsible shows, and the rows only
    /// the frame before the click has there are what came after it.
    /// Closing, the other way round.
    pub opens: bool,
    /// How far along it is: 0 as before the click, 1 as now
    pub at: f32,
    /// The motion it runs on, which tells one fold from the next
    pub motion: zui::motion::Transition<f32>,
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
    let floor = fold.notice.map(|row| {
        let top = (f32::from(row) * view.metrics.cell.height).round() as i32;
        lines.origin + top
    });
    let place = |place: Option<Place>| place.map(|place| place.above(floor));
    let mut kept = Vec::with_capacity(quads.len() + fold.gone.len());
    for (quad, row) in quads.drain(..).zip(rows) {
        match row {
            Some(row) => kept.extend(place(morph.now(row)).and_then(|place| place.put(quad))),
            None => kept.push(quad),
        }
    }
    for &(row, quad) in fold.gone {
        kept.extend(place(morph.before(row)).and_then(|place| place.put(quad)));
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

    /// The pixels from the top of `range` to the bottom of its last inked
    /// row, its rows' tops given by `top`; 0 when none is inked.
    fn reach(inked: &[bool], range: &Range<usize>, top: impl Fn(usize) -> i32) -> i32 {
        let ink = |index: &usize| inked.get(*index).copied().unwrap_or(false);
        range
            .clone()
            .rev()
            .find(ink)
            .map_or(0, |last| top(last + 1) - top(range.start))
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
    /// Where the moving columns are painted
    columns: PanelColumns,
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
        let (_, origin) = grid_origin(view);
        let x = u16::try_from(columns.start).ok()?;
        let mut tops: Vec<i32> = Vec::with_capacity(rows.len() + 1);
        for y in rows.start..=rows.end {
            let top = row_top(view, x, y);
            tops.push(tops.last().map_or(top, |&last| top.max(last)));
        }
        let cell = (view.metrics.cell.height as i32).max(1);
        let tallest = tops.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(cell);
        Some(Self {
            start: rows.start,
            tops,
            columns: PanelColumns::of(view, columns),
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
        if !self.columns.holds_middle(quad) || self.columns.is_border_stroke(quad) {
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

#[cfg(test)]
mod tests;
