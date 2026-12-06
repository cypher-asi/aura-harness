//! A node on the window's workflow canvas: its card, its rows and its
//! pins.
//!
//! ```text
//!   ╭──────────────────────╮
//!   │ ⚇  reviewer          │   the node's icon and its permanent agent
//!   ● ☁  cloud             ●   in-pin, placement, out-pin
//!   │ ✔  done              │   its status in the run shown
//!   ╰──────────────────────╯
//! ```
//!
//! The card is the design system's: `card_fill` inside a border of one
//! line in `card_border`, `muted` under the pointer and the accent when
//! selected. The ignition is a card like any other, told apart by its
//! icon ([`Icon::Ignition`], in the accent) and by having no in-pin, since
//! nothing leads into it. A pin ([`Icon::Pin`]) sits on the border's
//! middle row, muted, and lights in the accent under the pointer, as the
//! source of a wire being drawn, and as the in-pin that wire may end on;
//! the card that wire would end on lights its border in the accent too.

use super::{Color, Pen, Point};
use crate::canvas::pen::fit;
use crate::zui_paint::solid;
use aura_ui::design::{ICON_COLUMNS, ICON_GAP};
use aura_ui::icon::Icon;
use aura_ui_terminal::canvas::{Gesture, Hit, Node, NodeKind, Placement, RunStatus, Selected};
use aura_ui_terminal::canvas::{NODE_H, NODE_W};

/// The column a row's icon starts at, inside the border and its blank.
const ICON_AT: f32 = 2.0;
/// The column a row's words start at, after the icon and its gap.
#[allow(clippy::cast_precision_loss)]
const WORDS_AT: f32 = ICON_AT + (ICON_COLUMNS + ICON_GAP) as f32;
/// Columns a row's words may take before the border.
const ROOM: usize = NODE_W as usize - 2 - ICON_COLUMNS - ICON_GAP - 2;

impl Pen<'_, '_> {
    /// Node `index`: at its cell, or under the pointer while it is dragged.
    pub(super) fn node(&mut self, index: usize) {
        let editor = self.canvas.hosted.editor;
        let Some(node) = editor.graph().nodes.get(index) else {
            return;
        };
        let Some(rect) = editor.index().rect(index) else {
            return;
        };
        let (mut left, mut top) = (self.x(f32::from(rect.x)), self.y(f32::from(rect.y)));
        if let (
            Some(Gesture::Move {
                index: moving,
                grip,
                ..
            }),
            Some(pointer),
        ) = (editor.gesture(), self.canvas.pointer)
        {
            if *moving == index {
                // Smoothly under the pointer, held where it was grabbed.
                left = pointer.x - (f32::from(grip.0) + 0.5) * self.size.0;
                top = pointer.y - (f32::from(grip.1) + 0.5) * self.size.1;
            }
        }
        let width = (f32::from(rect.width) * self.size.0).round();
        let height = (f32::from(rect.height) * self.size.1).round();
        let (left, top) = (left.round(), top.round());
        let border = self.border_color(index);
        self.frame((left, top, width, height), border);
        self.rows(node, (left, top));
        self.pins(index, node.is_ignition(), (left, top, width));
    }

    /// The border's color: the accent when selected or when the wire
    /// being drawn would end on it, `muted` under the pointer, else the
    /// card's.
    fn border_color(&self, index: usize) -> Color {
        let editor = self.canvas.hosted.editor;
        let colors = self.canvas.colors;
        let target = matches!(
            editor.gesture(),
            Some(&Gesture::Connect { target: Some(t), .. }) if t == index
        );
        if target || editor.selected() == Some(Selected::Node(index)) {
            colors.primary
        } else if hovers(editor.hover(), index) {
            colors.muted
        } else {
            colors.card_border
        }
    }

    /// A node's card: filled, its border one line wide, the corners cut
    /// by a pixel a side of the line so they read as rounded.
    fn frame(&mut self, (left, top, width, height): (f32, f32, f32, f32), border: Color) {
        let edge = self.line();
        let round = edge.max(2.0);
        let inside = self.canvas.colors.card_fill;
        let out = &mut self.out.under;
        solid(
            out,
            (left + round, top, width - 2.0 * round, height),
            inside,
            0.0,
        );
        solid(
            out,
            (left, top + round, width, height - 2.0 * round),
            inside,
            0.0,
        );
        solid(
            out,
            (left + round, top, width - 2.0 * round, edge),
            border,
            0.0,
        );
        let bottom = top + height - edge;
        solid(
            out,
            (left + round, bottom, width - 2.0 * round, edge),
            border,
            0.0,
        );
        solid(
            out,
            (left, top + round, edge, height - 2.0 * round),
            border,
            0.0,
        );
        let right = left + width - edge;
        solid(
            out,
            (right, top + round, edge, height - 2.0 * round),
            border,
            0.0,
        );
    }

    /// The node's rows, each an icon then words: what it is and its
    /// name, its setting or placement, and its status in the run shown.
    fn rows(&mut self, node: &Node, (left, top): (f32, f32)) {
        let colors = self.canvas.colors;
        let size = self.size;
        let at = |column: f32, row: f32| (left + column * size.0, top + row * size.1);
        let (icon, mark, title) = match &node.kind {
            NodeKind::Ignition(trigger) => (Icon::Ignition, colors.primary, trigger.label()),
            NodeKind::Agent(step) => (Icon::Agent, colors.muted, step.definition.as_str()),
        };
        self.row_icon(icon, at(ICON_AT, 1.0), mark);
        self.write(&fit(title, ROOM), at(WORDS_AT, 1.0), colors.fg);
        match &node.kind {
            NodeKind::Ignition(trigger) => {
                let setting = fit(trigger.setting(), ROOM + ICON_COLUMNS + ICON_GAP);
                self.write(&setting, at(ICON_AT, 2.0), colors.muted);
            }
            NodeKind::Agent(step) => {
                let (icon, word) = match step.placement {
                    Placement::Cloud => (Icon::Cloud, "cloud"),
                    Placement::Local => (Icon::Laptop, "local"),
                };
                self.row_icon(icon, at(ICON_AT, 2.0), colors.muted);
                self.write(word, at(WORDS_AT, 2.0), colors.muted);
            }
        }
        let status = self
            .canvas
            .hosted
            .run
            .and_then(|run| run.status_of(&node.id));
        let (icon, word, color) = status_look(status, colors);
        self.row_icon(icon, at(ICON_AT, 3.0), color);
        self.write(word, at(WORDS_AT, 3.0), color);
    }

    /// Node `index`'s pins on its border's middle row: the out-pin on
    /// the right, and the in-pin on the left unless it is the ignition.
    fn pins(&mut self, index: usize, ignition: bool, (left, top, width): (f32, f32, f32)) {
        let editor = self.canvas.hosted.editor;
        let connect = match editor.gesture() {
            Some(&Gesture::Connect { from, target, .. }) => Some((from, target)),
            _ => None,
        };
        let hover = editor.hover();
        let lit_out =
            connect.is_some_and(|(from, _)| from == index) || hover == Some(Hit::Port(index));
        let lit_in = connect.is_some_and(|(_, target)| target == Some(index))
            || (connect.is_none() && hover == Some(Hit::InPort(index)));
        let colors = self.canvas.colors;
        let look = |lit: bool| if lit { colors.primary } else { colors.muted };
        let middle = top + (f32::from(NODE_H / 2) + 0.5) * self.size.1;
        let half = self.line() / 2.0;
        let size = self.icon_size();
        let out_pin = Point::new(left + width - half, middle);
        self.icon_at(Icon::Pin, out_pin, size, look(lit_out));
        if !ignition {
            self.icon_at(
                Icon::Pin,
                Point::new(left + half, middle),
                size,
                look(lit_in),
            );
        }
    }
}

/// Whether the pointer's `hover` is on node `index` or one of its pins.
fn hovers(hover: Option<Hit>, index: usize) -> bool {
    matches!(hover, Some(Hit::Node(i) | Hit::Port(i) | Hit::InPort(i)) if i == index)
}

/// How a node's status in the run shown reads: its kit icon, its word and
/// its color; idle before a run reaches it.
const fn status_look(
    status: Option<RunStatus>,
    colors: super::Colors,
) -> (Icon, &'static str, Color) {
    let Some(status) = status else {
        return (Icon::Idle, "idle", colors.muted);
    };
    let color = match status {
        RunStatus::Running | RunStatus::Ok => colors.success,
        RunStatus::Failed => colors.error,
        RunStatus::Pending | RunStatus::Cancelled => colors.muted,
    };
    (status.icon(), status.label(), color)
}
