// Pixel heights and offsets are rounded to whole pixels.
#![allow(clippy::cast_possible_truncation)]

//! Where each moving row is drawn part way through a fold: a row both
//! frames have moves from where it was to where it is, and the rows only
//! one of them has fill the gaps between those.

use super::{pairs, Before, Fold, Ink, Lines};
use crate::scene::Quad;
use std::ops::Range;

/// Where a row is drawn this frame: `dy` pixels lower, or higher when it
/// is negative, and cut to the pixel rows `clip` when it fills a gap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Place {
    dy: i32,
    clip: Option<(i32, i32)>,
}

impl Place {
    /// Cut to above pixel row `floor`, when there is one.
    pub(super) fn above(self, floor: Option<i32>) -> Self {
        let Some(floor) = floor else {
            return self;
        };
        let (top, bottom) = self.clip.unwrap_or((i32::MIN, floor));
        Self {
            clip: Some((top, bottom.min(floor))),
            ..self
        }
    }

    pub(super) fn put(self, quad: Quad) -> Option<Quad> {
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
pub(super) struct Shifts<'a> {
    pub(super) lines: &'a Lines,
    pub(super) old: &'a Before<'a>,
    pub(super) ahead: f32,
}

impl Shifts<'_> {
    pub(super) fn of(&self, (was, is): (usize, usize)) -> i32 {
        ((self.old.middle(was) - self.lines.middle(is)) * self.ahead).round() as i32
    }

    /// A row's edge `ahead` of the way back from `now` to `was`.
    fn edge(&self, was: i32, now: i32) -> i32 {
        now + ((was - now) as f32 * self.ahead).round() as i32
    }
}

/// The rows of each frame between the paired rows `upper` and `lower`, as
/// indices into the moving rows.
struct Gap {
    upper: (usize, usize),
    lower: Pair,
    now: Range<usize>,
    then: Range<usize>,
}

/// Where each row is drawn this frame, `None` for one that is not.
pub(super) struct Morph {
    start: u16,
    /// The rows of this frame
    now: Vec<Option<Place>>,
    /// The rows of the frame before the click; one this frame has too is
    /// drawn from this frame
    before: Vec<Option<Place>>,
}

impl Morph {
    pub(super) fn new(lines: &Lines, fold: &Fold<'_>, ink: &Ink) -> Self {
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
            morph.fill_gap(&shifts, ink, fold.opens, (upper, lower));
            upper = lower;
        }
        morph
    }

    /// Place the rows between the paired rows `upper` and `lower`, the
    /// ones of this frame or the ones of the frame before the click, in
    /// the gap between those two as they are drawn now. With nothing paired
    /// on one side, the gap grows or shrinks between the heights of what
    /// is painted in it before the click and now. Under a paired row, when
    /// both frames paint rows in the gap, both are drawn ([`Self::fill_both`]).
    fn fill_gap(
        &mut self,
        shifts: &Shifts<'_>,
        ink: &Ink,
        opens: bool,
        (upper, lower): (Pair, Pair),
    ) {
        let (lines, old) = (shifts.lines, shifts.old);
        let len = lines.len();
        let rows_now = upper.map_or(0, |(_, is)| is + 1)..lower.map_or(len, |(_, is)| is);
        let rows_then = upper.map_or(0, |(was, _)| was + 1)..lower.map_or(len, |(was, _)| was);
        let both = Ink::any(&ink.now, &rows_now) && Ink::any(&ink.then, &rows_then);
        if let Some(upper) = upper.filter(|_| both) {
            let gap = Gap {
                upper,
                lower,
                now: rows_now,
                then: rows_then,
            };
            self.fill_both(shifts, ink, opens, &gap);
            return;
        }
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

    /// Place the rows of both frames in `gap`, which both paint rows in,
    /// stacked: the collapsible's own rows under the paired row over the
    /// gap, cut where they have opened or closed to, then the rows that
    /// come after them, from there down. Opening, this frame's rows are
    /// the collapsible's and grow in, and the rows the frame before the
    /// click had are pushed down out of the gap; closing, the rows before
    /// the click shrink, and this frame's rise after them. Each side shows
    /// as much of what it paints as it has opened, so at the click the gap
    /// is as it was painted and at the end as it is now.
    fn fill_both(&mut self, shifts: &Shifts<'_>, ink: &Ink, opens: bool, gap: &Gap) {
        let (lines, old) = (shifts.lines, shifts.old);
        let (was, is) = gap.upper;
        let top = shifts.edge(old.top(was + 1), lines.top(is + 1));
        let bottom = gap
            .lower
            .map_or(lines.top(lines.len()), |(was, is)| {
                shifts.edge(old.top(was), lines.top(is))
            })
            .max(top);
        let shown = |reach: i32, part: f32| (reach as f32 * part).round() as i32;
        let now = shown(
            Ink::reach(&ink.now, &gap.now, |k| lines.top(k)),
            1.0 - shifts.ahead,
        );
        let then = shown(
            Ink::reach(&ink.then, &gap.then, |k| old.top(k)),
            shifts.ahead,
        );
        let (first, second) = if opens { (now, then) } else { (then, now) };
        let middle = (top + first).min(bottom);
        let end = (middle + second).min(bottom);
        let (now_at, then_at) = if opens {
            ((top, middle), (middle, end))
        } else {
            ((middle, end), (top, middle))
        };
        let dy = now_at.0 - lines.top(gap.now.start);
        for is in gap.now.clone() {
            self.now[is] = Some(Place {
                dy,
                clip: Some(now_at),
            });
        }
        let dy = then_at.0 - old.top(gap.then.start);
        for was in gap.then.clone() {
            self.before[was] = Some(Place {
                dy,
                clip: Some(then_at),
            });
        }
    }

    /// Where this frame's row `row` is drawn.
    pub(super) fn now(&self, row: u16) -> Option<Place> {
        *self.now.get(usize::from(row.checked_sub(self.start)?))?
    }

    /// Where the row `row` of the frame before the click is drawn.
    pub(super) fn before(&self, row: u16) -> Option<Place> {
        *self.before.get(usize::from(row.checked_sub(self.start)?))?
    }
}
