//! How tall a drawer's rows are, for a drawer docked between two
//! horizontal borders under the chat.
//!
//! A drawer is a list: its header and fold rows are single-line rows, its
//! items' lines are drawn at the two-line pitch, as every list's are
//! ([`ListPitch`]). It is measured in *units*: a front end's pixels at a
//! taller pitch, rows in a terminal. The drawer asks for the grid rows
//! its units take ([`DockPitch::rows_for`]) and fits its entries to the
//! units its rows leave ([`DockPitch::room`]).
//!
//! Invariants:
//! - At the default pitch (no gap) every line and row is one unit and
//!   nothing reaches past the rows, so `room(r) == r - 1`,
//!   `rows_for(u) == 1 + u` and `cap(r) == r`: a terminal lays a drawer
//!   out exactly as it did before there was a pitch.
//! - A cap of rows keeps a drawer's footprint: at a taller pitch it holds
//!   fewer lines, as every list does.
//! - `room(rows_for(u)) >= u`: a drawer given the rows it asked for fits
//!   what it asked them for.

use super::ITEM_ROWS;
use crate::app::ListPitch;

/// A drawer's pitch, in units: a front end's pixels at a taller pitch,
/// grid rows otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DockPitch {
    /// A grid row
    cell: usize,
    /// A line of an item, a merge, or the blank row before a fold row
    line: usize,
    /// A single-line row: the header, "Finished to-dos", `Show less`
    single: usize,
    /// How far the drawer's rows reach into each border stroke around
    /// them: half a cell, where a front end paints from stroke to stroke
    rise: usize,
}

impl DockPitch {
    /// The grid's own pitch: every row one unit.
    pub(crate) const GRID: Self = Self {
        cell: 1,
        line: 1,
        single: 1,
        rise: 0,
    };

    /// The pitch a drawer is drawn at under `pitch`.
    pub(crate) fn of(pitch: ListPitch) -> Self {
        if !pitch.is_tall() {
            return Self::GRID;
        }
        let item_rows = u16::try_from(ITEM_ROWS).unwrap_or(u16::MAX);
        Self {
            cell: usize::from(pitch.cell),
            line: usize::from(pitch.tall(item_rows)),
            single: usize::from(pitch.tall(1)),
            rise: usize::from(pitch.cell / 2),
        }
    }

    /// Units a line of an item takes.
    pub(crate) const fn line(self) -> usize {
        self.line
    }

    /// Units a single-line row takes.
    pub(crate) const fn single(self) -> usize {
        self.single
    }

    /// Units left under the header in a drawer `inner` rows tall inside
    /// its borders.
    pub(crate) fn room(self, inner: u16) -> usize {
        (usize::from(inner) * self.cell + 2 * self.rise).saturating_sub(self.single)
    }

    /// Rows inside its borders a drawer takes for its header and `units`
    /// under it: at least the header's.
    pub(crate) fn rows_for(self, units: usize) -> u16 {
        self.rows_reaching(units, 2 * self.rise)
    }

    /// Rows a band of the header and `units` under it takes when it
    /// starts under a border but stops short of the next one, so only its
    /// top reaches past its rows.
    pub(crate) fn rows_open(self, units: usize) -> u16 {
        self.rows_reaching(units, self.rise)
    }

    /// Rows inside its borders a strip of `lines` items' lines with no
    /// header takes, the plan bar's: its lines at the two-line pitch,
    /// reaching into both border strokes, at least one row.
    pub(crate) fn rows_for_lines(self, lines: usize) -> u16 {
        let need = (lines * self.line).saturating_sub(2 * self.rise);
        let rows = need.div_ceil(self.cell.max(1)).max(1);
        u16::try_from(rows).unwrap_or(u16::MAX)
    }

    /// The units under the header a cap of `rows` grid rows under it
    /// stands for: what a drawer as tall on screen as its header and
    /// those rows holds, whatever the lines in it.
    pub(crate) fn cap(self, rows: usize) -> usize {
        let inner = u16::try_from(rows.saturating_add(1)).unwrap_or(u16::MAX);
        self.room(inner)
    }

    /// Whole lines of an item that fit in `units`.
    pub(crate) const fn lines_in(self, units: usize) -> usize {
        match units.checked_div(self.line) {
            Some(lines) => lines,
            None => units,
        }
    }

    fn rows_reaching(self, units: usize, reach: usize) -> u16 {
        let need = (self.single + units).saturating_sub(reach);
        let rows = need.div_ceil(self.cell.max(1)).max(1);
        u16::try_from(rows).unwrap_or(u16::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKTOP: ListPitch = ListPitch { cell: 18, gap: 9 };

    #[test]
    fn the_grid_pitch_lays_a_drawer_out_in_rows() {
        let pitch = DockPitch::of(ListPitch::default());
        assert_eq!(pitch, DockPitch::GRID);
        for rows in 1..12 {
            assert_eq!(pitch.room(rows), usize::from(rows) - 1);
            assert_eq!(pitch.cap(usize::from(rows)), usize::from(rows));
        }
        for units in 0..12 {
            assert_eq!(usize::from(pitch.rows_for(units)), units + 1);
            assert_eq!(usize::from(pitch.rows_open(units)), units + 1);
            assert_eq!(pitch.lines_in(units), units);
        }
    }

    #[test]
    fn the_desktop_pitch_draws_lines_as_every_lists() {
        let pitch = DockPitch::of(DESKTOP);
        assert_eq!((pitch.single(), pitch.line()), (27, 23));
        // A folded header: one row between two strokes.
        assert_eq!(pitch.rows_for(0), 1);
        // The header and two lines: 73 pixels, in 64 plus 18 of reach.
        assert_eq!(pitch.rows_for(46), 4);
        assert_eq!(pitch.rows_open(46), 4);
        assert_eq!(pitch.lines_in(pitch.room(4)), 2);
        // A cap of ten rows under the header keeps the drawer eleven tall.
        assert_eq!(pitch.rows_for(pitch.cap(10)), 11);
    }

    #[test]
    fn a_strip_of_lines_takes_the_rows_its_lines_reach() {
        let grid = DockPitch::GRID;
        for lines in 1..8 {
            assert_eq!(usize::from(grid.rows_for_lines(lines)), lines);
        }
        let desktop = DockPitch::of(DESKTOP);
        let rows: Vec<u16> = (1..=5).map(|n| desktop.rows_for_lines(n)).collect();
        assert_eq!(rows, [1, 2, 3, 5, 6]);
        for lines in 1..20 {
            let rows = usize::from(desktop.rows_for_lines(lines));
            assert!(rows * 18 + 18 >= lines * desktop.line(), "{lines} fit");
        }
    }

    #[test]
    fn a_drawer_given_the_rows_it_asked_for_fits_what_it_asked_them_for() {
        let pitch = DockPitch::of(DESKTOP);
        for units in 0..400 {
            assert!(pitch.room(pitch.rows_for(units)) >= units, "{units}");
        }
    }
}
