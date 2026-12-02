//! A fold chevron turning on a click, and the list under it opening or
//! closing with the turn. When a click on a grid row flips the arrow on
//! it between `▸` and `▾`, the window draws the chevron turning from the
//! one to the other over [`TURN`], easing out, and the rows it reveals
//! grow or shrink with it, instead of switching at once. Rows folded
//! with keys switch at once.

use super::fold::{ListFold, Prior};
use crate::paint::Fold;
use crate::shapes;
use crate::shell::Shell;
use ratatui::buffer::Cell;
use ratatui::layout::Position;
use std::time::{Duration, Instant};

/// How long a chevron takes to turn.
const TURN: Duration = Duration::from_millis(150);
/// How long after a press its row is watched for an arrow that flips: a
/// click may fold a row only once the button comes up.
const WATCH: Duration = Duration::from_millis(500);

/// A press on a grid row, and the arrows the row held then.
#[derive(Debug)]
struct Press {
    row: u16,
    /// The arrows' columns, and whether each pointed down
    arrows: Vec<(u16, bool)>,
    at: Instant,
}

/// A chevron turning in its cell, in degrees from pointing right.
#[derive(Debug, Clone, Copy)]
struct Turn {
    cell: Position,
    from: f32,
    to: f32,
    started: Instant,
}

impl Turn {
    /// How far round it is at `now`.
    fn degrees(&self, now: Instant) -> f32 {
        let t = now.saturating_duration_since(self.started).as_secs_f32() / TURN.as_secs_f32();
        let eased = 1.0 - (1.0 - t.min(1.0)).powi(3);
        self.from + (self.to - self.from) * eased
    }

    /// Whether it ends pointing down.
    fn opens(&self) -> bool {
        self.to > 45.0
    }
}

/// The press watched for an arrow it flips, the chevron turning, and the
/// rows moving under it.
#[derive(Debug, Default)]
pub(in crate::shell) struct Turning {
    press: Option<Press>,
    turn: Option<Turn>,
    fold: Option<ListFold>,
}

impl Turning {
    /// Whether a chevron is turning, so frames are to keep coming.
    pub(in crate::shell) const fn active(&self) -> bool {
        self.turn.is_some()
    }

    /// Whether a press is watched for an arrow it flips.
    pub(in crate::shell) const fn watching(&self) -> bool {
        self.press.is_some()
    }

    /// The cell whose chevron is turning.
    pub(in crate::shell) fn chevron(&self) -> Option<Position> {
        self.turn.map(|turn| turn.cell)
    }

    /// How open the list is, 0 shut and 1 open, while a chevron turns.
    fn openness(&self, now: Instant) -> Option<f32> {
        Some((self.turn?.degrees(now) / 90.0).clamp(0.0, 1.0))
    }

    /// The list moving under the chevron, drawn as open as it is now.
    pub(in crate::shell) fn list(&self, now: Instant) -> Option<Fold<'_>> {
        let open = self.openness(now)?;
        self.fold.as_ref().map(|fold| fold.view(open))
    }
}

/// Whether `symbol` is a fold arrow, and whether it points down.
fn arrow(symbol: &str) -> Option<bool> {
    match symbol {
        "▸" => Some(false),
        "▾" => Some(true),
        _ => None,
    }
}

impl Shell {
    /// The left button went down on grid row `row` at `now`: watch the
    /// arrows on it for one the press flips.
    pub(super) fn watch_folds(&mut self, row: u16, now: Instant) {
        let turning = self.pointer.turning.turn;
        let arrows = self
            .row_cells(row)
            .iter()
            .zip(0..)
            .filter_map(|(cell, col)| {
                // A chevron still turning is where it is turning to.
                match turning.filter(|turn| turn.cell == Position::new(col, row)) {
                    Some(turn) => Some((col, turn.opens())),
                    None => Some((col, arrow(cell.symbol())?)),
                }
            })
            .collect();
        self.pointer.turning.press = Some(Press {
            row,
            arrows,
            at: now,
        });
    }

    /// The grid was drawn at `now`: an arrow the watched press flipped
    /// starts turning, and a chevron turning is drawn part way round in
    /// its cell until it is done. `prior` is the grid before this draw,
    /// when a press is being watched.
    pub(in crate::shell) fn turn_chevrons(&mut self, now: Instant, prior: Option<&Prior>) {
        let mut began = None;
        if let Some(press) = self.pointer.turning.press.take() {
            if let Some((cell, opens)) = self.flipped(&press, prior) {
                let under_way = self.pointer.turning.turn.filter(|turn| turn.cell == cell);
                let from =
                    under_way.map_or(if opens { 0.0 } else { 90.0 }, |turn| turn.degrees(now));
                self.pointer.turning.turn = Some(Turn {
                    cell,
                    from,
                    to: if opens { 90.0 } else { 0.0 },
                    started: now,
                });
                began = Some(opens);
            } else if now.saturating_duration_since(press.at) < WATCH {
                self.pointer.turning.press = Some(press);
            }
        }
        if let Some(opens) = began {
            self.pointer.turning.fold = prior.and_then(|prior| ListFold::build(self, prior, opens));
        }
        let turning = &mut self.pointer.turning.turn;
        *turning = turning.filter(|turn| now.saturating_duration_since(turn.started) < TURN);
        if turning.is_none() {
            self.pointer.turning.fold = None;
        }
        let Some(turn) = *turning else {
            return;
        };
        if !self.drawn_alone(turn.cell) {
            return;
        }
        let chevron = shapes::chevron(turn.degrees(now));
        let flipped = |cell: &&mut Cell| arrow(cell.symbol()) == Some(turn.opens());
        let at = usize::from(turn.cell.y) * usize::from(self.cols) + usize::from(turn.cell.x);
        if let Some(cell) = self.cells.get_mut(at).filter(flipped) {
            cell.set_char(chevron);
        }
        let (x, y) = (turn.cell.x, turn.cell.y);
        for list in &mut self.lists {
            if let Some(cell) = list.cell_mut(x, y).filter(flipped) {
                cell.set_char(chevron);
            }
        }
    }

    /// The arrow `press` flipped. Usually it is still on that row. A chat
    /// list grows upward into the column, so the header can leave the row
    /// the press was on; then it is the nearest arrow in the same column
    /// that points the other way and did not already.
    fn flipped(&self, press: &Press, prior: Option<&Prior>) -> Option<(Position, bool)> {
        let cells = self.row_cells(press.row);
        if let Some((col, opens)) = press.arrows.iter().find_map(|&(col, down)| {
            let now_down = arrow(cells.get(usize::from(col))?.symbol())?;
            (now_down != down).then_some((col, now_down))
        }) {
            return Some((Position::new(col, press.row), opens));
        }
        let prior = prior?;
        let mut best: Option<(u16, Position, bool)> = None;
        for &(col, down) in &press.arrows {
            if arrow(cells.get(usize::from(col))?.symbol()).is_some() {
                continue;
            }
            for row in 0..self.rows {
                if row == press.row {
                    continue;
                }
                let Some(now_down) = arrow(
                    self.row_cells(row)
                        .get(usize::from(col))
                        .map(|cell| cell.symbol())
                        .unwrap_or(""),
                ) else {
                    continue;
                };
                if now_down == down {
                    continue;
                }
                if prior.arrow_down(col, row) == Some(now_down) {
                    continue;
                }
                let distance = row.abs_diff(press.row);
                if best.as_ref().is_none_or(|(near, _, _)| distance < *near) {
                    best = Some((distance, Position::new(col, row), now_down));
                }
            }
        }
        best.map(|(_, at, opens)| (at, opens))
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
            started,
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
        assert!(back.degrees(started + TURN).abs() < f32::EPSILON);
    }
}
