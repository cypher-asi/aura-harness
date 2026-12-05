// Cell coordinates become pixel positions.
#![allow(clippy::cast_possible_truncation)]

//! The input box sliding down out of the Chat column when the chat panel
//! switches to TERMINAL or SWARM, and back up when it switches to CHAT.
//!
//! The terminal UI switches at once: on CHAT the box sits under the chat
//! body and the sections, the rule `├──┤` on its top; on TERMINAL and
//! SWARM the column ends on the row the box's bottom border was on
//! ([`aura_ui_terminal::InputSlot`]). While the switch runs, the quads
//! already painted for the frame are moved by whole pixels instead. One
//! value says how far the box is hidden, 0 in place and 1 slid away, and
//! puts the rule's pixel row, the line, between its row and the bottom
//! row:
//!
//! - The stack, the body and the sections above the rule, moves as one
//!   block so that its bottom sits on the line, cut between the body's
//!   first row and the line. It never leaves a gap over the box and never
//!   shows both tabs at once.
//! - The band, the rule and the box's rows, moves down with the line, cut
//!   between the line and the bottom border's stroke: it slides behind
//!   the bottom border and its rule lands on that border's line.
//!
//! The bottom row, the footer, the title bar and the upright strokes of
//! the side borders stay where the frame painted them: both layouts have
//! them in the same place. A frame without the box (TERMINAL) slides the
//! band kept from the last frame that had it ([`InputBand`]). A spinner
//! in the band or the stack moves and is cut with it, so the next steps
//! of its animation are stamped where it was moved to.

use super::columns::{row_top, PanelColumns};
use super::{Painter, View};
use crate::geom::{Point, Rectangle};
use crate::scene::Quad;
use crate::shapes;
use aura_ui_terminal::InputSlot;

/// Where the Chat column's parts are painted, in window pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputPlace {
    columns: PanelColumns,
    /// The grid rows of the body's first row and of the bottom row: what
    /// stays the same between the two ends of a switch, where the pixel
    /// rows may not (SWARM's list stretches its rows on the desktop)
    rows: (u16, u16),
    /// The top of the body's first row
    body: i32,
    /// The top of the rule's row, while the frame draws the box
    rule: Option<i32>,
    /// The top of the bottom row
    bottom: i32,
    /// The top of the bottom border's stroke, where the band is cut
    stroke: i32,
}

/// The rule and the box's rows as painted on a frame that drew the box,
/// and where that frame put the rule's row.
#[derive(Debug, Clone, PartialEq)]
pub struct InputBand {
    quads: Vec<Quad>,
    rule: i32,
}

impl InputPlace {
    /// Where `view` paints the Chat column of `slot`; `None` for a column
    /// with no rows between its body and its bottom.
    #[must_use]
    pub fn of(view: &View<'_>, slot: InputSlot) -> Option<Self> {
        if slot.width < 2 || slot.bottom <= slot.body {
            return None;
        }
        let columns = usize::from(slot.x)..usize::from(slot.x) + usize::from(slot.width);
        let top = |y: u16| row_top(view, slot.x, y);
        let bottom = top(slot.bottom);
        let cell = Rectangle::new(Point::new(0.0, 0.0), view.metrics.cell);
        let stroke = shapes::horizontal_line('─', cell).map_or(0.0, |(y, _)| y.floor());
        Some(Self {
            columns: PanelColumns::of(view, &columns),
            rows: (slot.body, slot.bottom),
            body: top(slot.body),
            rule: slot.rule.map(top),
            bottom,
            stroke: bottom + stroke as i32,
        })
    }

    /// Whether the frame draws the box.
    #[must_use]
    pub const fn shows_box(&self) -> bool {
        self.rule.is_some()
    }

    /// Whether `other` is the same column in the same place, the box
    /// drawn in it or not: the two ends of a switch. The column's pixel
    /// columns and its grid rows are compared, not its pixel rows: a list
    /// the desktop paints in the body (SWARM's) stretches the rows it
    /// holds, the body's first and the bottom one included.
    #[must_use]
    pub fn same_column(&self, other: &Self) -> bool {
        self.columns == other.columns && self.rows == other.rows
    }

    /// The band of `quads`, painted for this place; `None` when the frame
    /// draws no box.
    #[must_use]
    pub fn band(&self, quads: &[Quad]) -> Option<InputBand> {
        let rule = self.rule?;
        let quads = quads
            .iter()
            .copied()
            .filter(|&quad| self.moves(quad, rule, self.bottom))
            .collect();
        Some(InputBand { quads, rule })
    }

    /// Move `quads`, painted for this place, to the box `hidden` of the way
    /// slid away, 0 to 1: the frame's own band when it draws the box, else
    /// `band`, the one kept from the last frame that did.
    pub fn slide(&self, quads: &mut Vec<Quad>, band: Option<&InputBand>, hidden: f32) {
        let Some(rule) = self.rule.or(band.map(|band| band.rule)) else {
            return;
        };
        let line = rule + ((self.bottom - rule) as f32 * hidden.clamp(0.0, 1.0)).round() as i32;
        let stack_end = self.rule.unwrap_or(self.bottom);
        let lift = line - stack_end;
        let mut kept = Vec::with_capacity(quads.len() + band.map_or(0, |b| b.quads.len()));
        for quad in quads.drain(..) {
            if self.moves(quad, self.body, stack_end) {
                kept.extend(quad.lowered(lift).clipped(self.body, line));
            } else if self.rule.is_some() && self.moves(quad, rule, self.bottom) {
                kept.extend(quad.lowered(lift).clipped(line, self.stroke));
            } else {
                kept.push(quad);
            }
        }
        if let Some(band) = band.filter(|_| self.rule.is_none()) {
            let lower = line - band.rule;
            let moved = band.quads.iter().map(|quad| quad.lowered(lower));
            kept.extend(moved.filter_map(|quad| quad.clipped(line, self.stroke)));
        }
        *quads = kept;
    }

    /// Whether `quad` moves as part of the pixel rows `top..end` of the
    /// column: its middle is in them, and it is not a side border's
    /// upright stroke.
    fn moves(&self, quad: Quad, top: i32, end: i32) -> bool {
        if quad.w == 0 || quad.h == 0 || !self.columns.holds_middle(quad) {
            return false;
        }
        let cy = quad.y.saturating_add_unsigned(quad.h / 2);
        (top..end).contains(&cy) && !self.columns.is_border_stroke(quad)
    }
}

impl Painter {
    /// The band of the scene last painted, for `place`.
    #[must_use]
    pub fn input_band(&self, place: &InputPlace) -> Option<InputBand> {
        place.band(&self.scene.quads)
    }

    /// Slide the box of the scene last painted, for `place`, `hidden` of
    /// the way away ([`InputPlace::slide`]).
    pub fn slide_input(&mut self, place: &InputPlace, band: Option<&InputBand>, hidden: f32) {
        place.slide(&mut self.scene.quads, band, hidden);
    }
}

#[cfg(test)]
#[path = "input_slide_tests.rs"]
mod tests;
