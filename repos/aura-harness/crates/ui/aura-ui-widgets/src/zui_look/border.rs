//! A box's border in cells: each side a line of box-drawing characters
//! through the middle of its cells, merged into whatever line a cell
//! holds already, so two boxes that meet make one joint (`├`, `┬`, `┼`).
//!
//! A side reaches the box's corner unless the side it meets there is
//! drawn too; then the two make the corner (`┌`). A side's end that
//! lands on a line already drawn stops in the middle of its cell,
//! joining that line (`├` rather than `┼`): a rule across a frame meets
//! its sides, and a line laid along another recolours it as it is. A border 1 wide is a
//! light line, merged with ratatui's exact strategy; a wider one is a
//! heavy line laid over what is there, as a scrollbar's thumb is.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect as Area;
use ratatui::style::Color as TermColor;
use ratatui::symbols::merge::MergeStrategy;
use zui::style::Sides;

/// Light lines by the ways they go: right, left, down and up, as bits.
const LIGHT: [&str; 16] = [
    "", "╶", "╴", "─", "╷", "┌", "┐", "┬", "╵", "└", "┘", "┴", "│", "├", "┤", "┼",
];
/// Heavy lines, as [`LIGHT`].
const HEAVY: [&str; 16] = [
    "", "╺", "╸", "━", "╻", "┏", "┓", "┳", "╹", "┗", "┛", "┻", "┃", "┣", "┫", "╋",
];

/// Which ways a cell's line goes from its middle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Ways {
    up: bool,
    down: bool,
    left: bool,
    right: bool,
}

impl Ways {
    /// `self` without the ways `other` goes.
    const fn without(self, other: Self) -> Self {
        Self {
            up: self.up && !other.up,
            down: self.down && !other.down,
            left: self.left && !other.left,
            right: self.right && !other.right,
        }
    }

    const fn union(self, other: Self) -> Self {
        Self {
            up: self.up || other.up,
            down: self.down || other.down,
            left: self.left || other.left,
            right: self.right || other.right,
        }
    }

    /// The box-drawing character of these ways, light or `heavy`.
    fn symbol(self, heavy: bool) -> Option<&'static str> {
        let index = usize::from(self.right)
            | usize::from(self.left) << 1
            | usize::from(self.down) << 2
            | usize::from(self.up) << 3;
        let set = if heavy { &HEAVY } else { &LIGHT };
        set.get(index).copied().filter(|symbol| !symbol.is_empty())
    }

    /// The ways the line `symbol` goes, if it is one.
    fn of(symbol: &str) -> Option<Self> {
        let at = LIGHT
            .iter()
            .chain(HEAVY.iter())
            .position(|known| !known.is_empty() && *known == symbol)?
            % 16;
        Some(Self {
            right: at & 1 != 0,
            left: at & 2 != 0,
            down: at & 4 != 0,
            up: at & 8 != 0,
        })
    }
}

/// A cell of a border: where it is, the ways its line goes, and those of
/// them that run out to a side's end.
type Stroke = ((u16, u16), Ways, Ways);

/// The cells the `sides` of the box over `at` run through.
fn strokes(at: Area, sides: Sides) -> Vec<Stroke> {
    let mut cells: Vec<Stroke> = Vec::new();
    let mut add = |x: u16, y: u16, ways: Ways, ends: Ways| match cells
        .iter_mut()
        .find(|(at, _, _)| *at == (x, y))
    {
        Some((_, held, out)) => {
            *held = held.union(ways);
            *out = out.union(ends);
        }
        None => cells.push(((x, y), ways, ends)),
    };
    let (right, bottom) = (at.right() - 1, at.bottom() - 1);
    for (on, y) in [(sides.top, at.y), (sides.bottom, bottom)] {
        for x in (at.left()..at.right()).filter(|_| on) {
            let (first, last) = (x == at.x, x == right);
            let ends = Ways {
                left: first && !sides.left,
                right: last && !sides.right,
                ..Ways::default()
            };
            let ways = Ways {
                left: !(first && sides.left),
                right: !(last && sides.right),
                ..Ways::default()
            };
            add(x, y, ways, ends);
        }
    }
    for (on, x) in [(sides.left, at.x), (sides.right, right)] {
        for y in (at.top()..at.bottom()).filter(|_| on) {
            let (first, last) = (y == at.y, y == bottom);
            let ends = Ways {
                up: first && !sides.top,
                down: last && !sides.bottom,
                ..Ways::default()
            };
            let ways = Ways {
                up: !(first && sides.top),
                down: !(last && sides.bottom),
                ..Ways::default()
            };
            add(x, y, ways, ends);
        }
    }
    cells
}

/// Draw the `sides` of the box over the cells of `at`, in `color`,
/// only where `clip` lets it.
pub(super) fn draw(
    buf: &mut Buffer,
    (at, clip): (Area, Area),
    (sides, heavy): (Sides, bool),
    color: TermColor,
) {
    if at.width == 0 || at.height == 0 {
        return;
    }
    let cells = strokes(at, sides);
    for ((x, y), ways, ends) in cells {
        if !clip.contains((x, y).into()) {
            continue;
        }
        if let Some(cell) = buf.cell_mut((x, y)) {
            let symbol = cell.symbol();
            let rounded = matches!(symbol, "╭" | "╮" | "╰" | "╯");
            let joins = !heavy && (rounded || Ways::of(symbol).is_some());
            let ways = if joins { ways.without(ends) } else { ways };
            let Some(symbol) = ways.symbol(heavy) else {
                continue;
            };
            if heavy {
                cell.set_symbol(symbol);
            } else {
                cell.merge_symbol(symbol, MergeStrategy::Exact);
            }
            cell.fg = color;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(buf: &Buffer) -> Vec<String> {
        (buf.area.top()..buf.area.bottom())
            .map(|y| {
                (buf.area.left()..buf.area.right())
                    .map(|x| buf[(x, y)].symbol())
                    .collect()
            })
            .collect()
    }

    fn drawn(boxes: &[(Area, Sides)]) -> Vec<String> {
        let area = Area::new(0, 0, 6, 4);
        let mut buf = Buffer::empty(area);
        for &(at, sides) in boxes {
            draw(&mut buf, (at, area), (sides, false), TermColor::Gray);
        }
        rows(&buf)
    }

    #[test]
    fn every_side_makes_a_box_with_its_corners() {
        assert_eq!(
            drawn(&[(Area::new(0, 0, 6, 4), Sides::ALL)]),
            ["┌────┐", "│    │", "│    │", "└────┘"]
        );
    }

    #[test]
    fn open_sides_run_to_the_edge_and_rules_join_what_they_meet() {
        let frame = (Area::new(0, 0, 6, 4), Sides::ALL.open_bottom());
        let rule = (Area::new(0, 2, 6, 1), Sides::TOP);
        let down = (Area::new(3, 0, 1, 4), Sides::LEFT);
        assert_eq!(
            drawn(&[frame, rule, down]),
            ["┌──┬─┐", "│  │ │", "├──┼─┤", "│  │ │"]
        );
    }

    #[test]
    fn a_side_running_into_a_corner_makes_a_joint() {
        let frame = (Area::new(0, 1, 6, 3), Sides::ALL);
        let left = (Area::new(0, 0, 1, 1), Sides::LEFT);
        let stub = (Area::new(0, 0, 1, 2), Sides::LEFT);
        let right = (Area::new(5, 0, 1, 2), Sides::LEFT);
        assert_eq!(
            drawn(&[frame, left, stub, right]),
            ["│    │", "├────┤", "│    │", "└────┘"]
        );
    }

    #[test]
    fn a_line_laid_along_another_keeps_its_joints_and_takes_its_colour() {
        let area = Area::new(0, 0, 6, 2);
        let mut buf = Buffer::empty(area);
        draw(&mut buf, (area, area), (Sides::ALL, false), TermColor::Gray);
        let lit = Area::new(0, 0, 3, 1);
        draw(&mut buf, (lit, area), (Sides::TOP, false), TermColor::Cyan);
        assert_eq!(rows(&buf), ["┌────┐", "└────┘"]);
        assert_eq!(buf[(0, 0)].fg, TermColor::Cyan);
        assert_eq!(buf[(3, 0)].fg, TermColor::Gray);
    }

    #[test]
    fn a_heavy_line_lies_over_a_light_one() {
        let area = Area::new(0, 0, 1, 2);
        let mut buf = Buffer::empty(area);
        draw(
            &mut buf,
            (area, area),
            (Sides::LEFT, false),
            TermColor::Gray,
        );
        let thumb = Area::new(0, 1, 1, 1);
        draw(
            &mut buf,
            (thumb, area),
            (Sides::LEFT, true),
            TermColor::White,
        );
        assert_eq!(rows(&buf), ["│", "┃"]);
        assert_eq!(buf[(0, 1)].fg, TermColor::White);
    }
}
