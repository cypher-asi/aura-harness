//! A fold chevron turning on a click, and the list under it opening or
//! closing with the turn. A click that changes how far a collapsible is
//! open, as the component drawing it records ([`FoldControl`]), moves
//! the rows around it with the one fold motion (a [`Transition`] from 0 to
//! 1 on [`FOLD_MOTION`]), whether a
//! chevron flipped or a drawer's `+N more`, `less`, maximize or `Show
//! less` did it. When a click on a grid row flips the arrow on it between
//! `▸` and `▾`, or between Carbon's fold icons where a heading writes
//! them, the window also draws the chevron turning from the one to the
//! other, and a row no component records still opens or closes on the
//! flip. A busy agent's spinner stands in for its fold marker, so a click
//! that folds it has no arrow to turn; the rows under it open or close
//! the same way. Rows folded with keys switch at once.

use super::fold::{likeness, spinner, ListFold, Prior};
use crate::paint::Fold;
use crate::shapes;
use crate::shell::Shell;
use aura_ui::design::FOLD_MOTION;
use aura_ui_terminal::{FoldControl, FoldExtent};
use ratatui::buffer::Cell;
use ratatui::layout::Position;
use std::cmp::Reverse;
use std::time::{Duration, Instant};
use zui::motion::Transition;

/// How long after a press its row is watched for an arrow that flips: a
/// click may fold a row only once the button comes up.
const WATCH: Duration = Duration::from_millis(500);

/// A press on a grid cell, and the arrows its row held then.
#[derive(Debug)]
struct Press {
    cell: Position,
    /// The arrows' columns, and whether each pointed down
    arrows: Vec<(u16, bool)>,
    /// The press landed on a fold marker: an arrow, or the spinner that
    /// stands in for one on a busy agent
    on_marker: bool,
    /// The collapsible the press landed on, as it was drawn then
    control: Option<FoldControl>,
    at: Instant,
}

/// A chevron turning in its cell, in degrees from pointing right.
#[derive(Debug, Clone, Copy)]
struct Turn {
    cell: Position,
    from: f32,
    to: f32,
    motion: Transition<f32>,
}

impl Turn {
    /// How far round it is at `now`.
    fn degrees(&self, now: Instant) -> f32 {
        self.from + (self.to - self.from) * self.motion.progress(now)
    }

    /// Whether it ends pointing down.
    fn opens(&self) -> bool {
        self.to > 45.0
    }
}

/// The press watched for an arrow it flips, the chevron turning, and the
/// rows moving under it since they started.
#[derive(Debug, Default)]
pub(in crate::shell) struct Turning {
    press: Option<Press>,
    turn: Option<Turn>,
    fold: Option<(ListFold, Transition<f32>)>,
}

impl Turning {
    /// Whether a chevron is turning or a list moving, so frames are to
    /// keep coming.
    pub(in crate::shell) const fn active(&self) -> bool {
        self.turn.is_some() || self.fold.is_some()
    }

    /// Whether a press is watched for an arrow it flips.
    pub(in crate::shell) const fn watching(&self) -> bool {
        self.press.is_some()
    }

    /// The list moving around its fold, drawn as far along as it is now.
    pub(in crate::shell) fn list(&self, now: Instant) -> Option<Fold<'_>> {
        let (fold, motion) = self.fold.as_ref()?;
        Some(fold.view(*motion, motion.progress(now)))
    }

    /// The fold motion the rows move with, while they move.
    #[cfg(test)]
    pub(in crate::shell) fn motion(&self) -> Option<Transition<f32>> {
        self.fold.as_ref().map(|(_, motion)| *motion)
    }
}

/// How far `extent` is open, to tell a press that opens a collapsible
/// further (`+N more`, maximize) from one that closes it (`less`,
/// restore).
const fn openness(extent: FoldExtent) -> u8 {
    match extent {
        FoldExtent::Folded => 0,
        FoldExtent::Open => 1,
        FoldExtent::Expanded => 2,
        FoldExtent::Maximized => 3,
    }
}

/// Whether `symbol` is a fold arrow of either face, and whether it
/// points down.
fn arrow(symbol: &str) -> Option<bool> {
    shapes::fold_arrow(symbol).map(|(down, _)| down)
}

impl Shell {
    /// The left button went down on grid cell `cell` at `now`: watch the
    /// arrows on its row for one the press flips.
    pub(super) fn watch_folds(&mut self, cell: Position, now: Instant) {
        let turning = self.pointer.turning.turn;
        let row = self.row_cells(cell.y);
        let arrows = row
            .iter()
            .zip(0..)
            .filter_map(|(shown, col)| {
                // A chevron still turning is where it is turning to.
                match turning.filter(|turn| turn.cell == Position::new(col, cell.y)) {
                    Some(turn) => Some((col, turn.opens())),
                    None => Some((col, arrow(shown.symbol())?)),
                }
            })
            .collect();
        let on_marker = turning.is_some_and(|turn| turn.cell == cell)
            || row.get(usize::from(cell.x)).is_some_and(|shown| {
                let symbol = shown.symbol();
                arrow(symbol).is_some() || spinner(symbol)
            });
        let control = self.tabs.front().tui.fold_control_at(cell);
        self.pointer.turning.press = Some(Press {
            cell,
            arrows,
            on_marker,
            control,
            at: now,
        });
    }

    /// The grid was drawn at `now`: an arrow the watched press flipped
    /// starts turning, the rows around it start moving from where `prior`,
    /// the grid before this draw, had them, and a chevron turning is drawn
    /// part way round in its cell until it is done.
    pub(in crate::shell) fn turn_chevrons(&mut self, now: Instant, prior: Option<&Prior>) {
        if let Some(press) = self.pointer.turning.press.take() {
            self.follow_press(press, now, prior);
        }
        let turning = &mut self.pointer.turning;
        turning.turn = turning.turn.filter(|turn| turn.motion.running(now));
        turning.fold = turning
            .fold
            .take()
            .filter(|(_, motion)| motion.running(now));
        if let Some(turn) = turning.turn {
            self.draw_turn(turn, now);
        }
    }

    /// What the watched `press` did by the draw at `now`: the collapsible
    /// it landed on opened, closed, expanded or shrank, or an arrow on its
    /// row flipped. Either moves the rows around it from where `prior` had
    /// them; a flipped arrow turns. A press that undoes the fold still
    /// running turns it back from where it got to, rows and chevron. A
    /// press that did neither yet is watched a while longer.
    fn follow_press(&mut self, press: Press, now: Instant, prior: Option<&Prior>) {
        let changed = self.changed_control(&press);
        let flipped = self.flipped(&press, prior, changed.map(|(at, ..)| at.y));
        let opens = changed
            .map(|(.., opens)| opens)
            .or(flipped.map(|(_, opens)| opens));
        let (marker, from) = match changed {
            Some((at, from, _)) => (Some(at), from),
            None => {
                let marker = flipped
                    .map(|(cell, _)| cell)
                    .or_else(|| press.on_marker.then_some(press.cell));
                (marker, press.cell.y)
            }
        };
        let fold = marker
            .zip(prior)
            .and_then(|(at, prior)| ListFold::build(self, prior, at, (from, opens)));
        let back = self.turned_back(fold.as_ref(), now);
        if let Some(flipped) = flipped {
            self.start_turn(flipped, back, now);
        }
        if flipped.is_some() || changed.is_some() || fold.is_some() {
            let motion = back.unwrap_or_else(|| Transition::new(0.0, 1.0, now, FOLD_MOTION));
            self.pointer.turning.fold = fold.map(|fold| (fold, motion));
        } else if now.saturating_duration_since(press.at) < WATCH {
            self.pointer.turning.press = Some(press);
        }
    }

    /// The motion back of the fold still running at `now` that `fold`
    /// undoes, from where it got to.
    fn turned_back(&self, fold: Option<&ListFold>, now: Instant) -> Option<Transition<f32>> {
        let (running, motion) = self.pointer.turning.fold.as_ref()?;
        let undoes = motion.running(now) && fold?.reverses(running);
        undoes.then(|| {
            let mut back = *motion;
            back.retarget(motion.origin(), now);
            back
        })
    }

    /// Turn the chevron at `cell`, which now points down when `opens`. On
    /// the motion `back`, turning a fold back, it goes round from its
    /// rest on that motion, which starts it where the turn undone had got
    /// to; otherwise from where a turn still under way in the cell is.
    fn start_turn(
        &mut self,
        (cell, opens): (Position, bool),
        back: Option<Transition<f32>>,
        now: Instant,
    ) {
        let (rest, to) = if opens { (0.0, 90.0) } else { (90.0, 0.0) };
        let turn = match back {
            Some(motion) => Turn {
                cell,
                from: rest,
                to,
                motion,
            },
            None => {
                let under_way = self.pointer.turning.turn.filter(|turn| turn.cell == cell);
                Turn {
                    cell,
                    from: under_way.map_or(rest, |turn| turn.degrees(now)),
                    to,
                    motion: Transition::new(0.0, 1.0, now, FOLD_MOTION),
                }
            }
        };
        self.pointer.turning.turn = Some(turn);
    }

    /// Where the collapsible `press` landed on is now, the row it was on,
    /// and whether it opened further, when the press changed how far it is
    /// open: the component that draws it says so ([`FoldControl`]),
    /// whatever its chevron did.
    fn changed_control(&self, press: &Press) -> Option<(Position, u16, bool)> {
        let was = press.control?;
        let now = self.tabs.front().tui.fold_control(was.key)?;
        let opens = openness(now.extent) > openness(was.extent);
        (now.extent != was.extent).then_some((now.anchor, was.anchor.y, opens))
    }

    /// Draw `turn`'s chevron part way round at `now`, in the face of the
    /// arrow it turns to, in the grid and in a hosted list.
    fn draw_turn(&mut self, turn: Turn, now: Instant) {
        if !self.drawn_alone(turn.cell) {
            return;
        }
        let degrees = turn.degrees(now);
        let turned = |cell: &mut Cell| {
            if let Some((down, face)) = shapes::fold_arrow(cell.symbol()) {
                if down == turn.opens() {
                    cell.set_char(shapes::chevron_in(face, degrees));
                }
            }
        };
        let at = usize::from(turn.cell.y) * usize::from(self.cols) + usize::from(turn.cell.x);
        if let Some(cell) = self.cells.get_mut(at) {
            turned(cell);
        }
        let (x, y) = (turn.cell.x, turn.cell.y);
        for list in &mut self.lists {
            if let Some(cell) = list.held_mut(x, y) {
                turned(cell);
            }
        }
    }

    /// The arrow `press` flipped. Usually it is still on that row, or on
    /// the row the collapsible it landed on moved to (`moved`). A chat
    /// list grows upward into the column, so the header can leave the row
    /// the press was on; then it is an arrow in the same column that points
    /// the other way and did not already: the one on the row that starts
    /// most like the pressed row did, the nearest of those.
    fn flipped(
        &self,
        press: &Press,
        prior: Option<&Prior>,
        moved: Option<u16>,
    ) -> Option<(Position, bool)> {
        let row = press.cell.y;
        if let Some(found) =
            (moved.into_iter().chain([row])).find_map(|y| self.flipped_on(press, y))
        {
            return Some(found);
        }
        let cells = self.row_cells(row);
        let prior = prior?;
        let mut best: Option<((Reverse<usize>, u16), Position, bool)> = None;
        for &(col, down) in &press.arrows {
            if arrow(cells.get(usize::from(col))?.symbol()).is_some() {
                continue;
            }
            for other in 0..self.rows {
                if other == row {
                    continue;
                }
                let Some(now_down) = arrow(
                    self.row_cells(other)
                        .get(usize::from(col))
                        .map_or("", Cell::symbol),
                ) else {
                    continue;
                };
                if now_down == down {
                    continue;
                }
                if prior.arrow_down(col, other) == Some(now_down) {
                    continue;
                }
                let at = Position::new(col, other);
                let rank = (Reverse(likeness(self, prior, at, row)), other.abs_diff(row));
                if best.as_ref().is_none_or(|(near, _, _)| rank < *near) {
                    best = Some((rank, at, now_down));
                }
            }
        }
        best.map(|(_, at, opens)| (at, opens))
    }

    /// An arrow on grid row `row`, in a column the press found one in,
    /// that points the other way than that one did.
    fn flipped_on(&self, press: &Press, row: u16) -> Option<(Position, bool)> {
        let cells = self.row_cells(row);
        press.arrows.iter().find_map(|&(col, down)| {
            let now_down = arrow(cells.get(usize::from(col))?.symbol())?;
            (now_down != down).then_some((Position::new(col, row), now_down))
        })
    }

    /// The cells of grid row `row`, as last shown: a hosted panel's arrows
    /// are in its view, not in the grid it left blank.
    fn row_cells(&self, row: u16) -> std::borrow::Cow<'_, [Cell]> {
        self.shown_row(row)
    }

    /// Whether cell `at` is drawn on its own, and not set in the
    /// proportional face with the text around it.
    fn drawn_alone(&self, at: Position) -> bool {
        let covers =
            |y: u16, x: u16, width: u16| y == at.y && (x..x.saturating_add(width)).contains(&at.x);
        let prose = |row: &aura_ui_terminal::ProseRow| {
            let indent = row.indent.min(row.width);
            covers(row.y, row.x + indent, row.width - indent)
        };
        !self
            .content
            .iter()
            .any(|run| covers(run.y, run.x, run.width))
            && !self.prose.iter().any(prose)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_eases_out_from_where_it_starts_to_where_it_ends() {
        let started = Instant::now();
        let turn = Turn {
            cell: Position::new(0, 0),
            from: 0.0,
            to: 90.0,
            motion: Transition::new(0.0, 1.0, started, FOLD_MOTION),
        };
        let at = |ms: u64| turn.degrees(started + Duration::from_millis(ms));
        assert!(at(0).abs() < f32::EPSILON);
        assert!(
            at(50) > 45.0,
            "most of the way a third of the time in: {}",
            at(50)
        );
        assert!(at(100) < 90.0 && at(100) > at(50));
        assert!((at(150) - 90.0).abs() < f32::EPSILON);
        assert!((at(400) - 90.0).abs() < f32::EPSILON, "it stays");
        let back = Turn {
            from: 60.0,
            to: 0.0,
            ..turn
        };
        assert!((back.degrees(started) - 60.0).abs() < f32::EPSILON);
        assert!(back.degrees(started + aura_ui::design::FOLD).abs() < f32::EPSILON);
    }
}
