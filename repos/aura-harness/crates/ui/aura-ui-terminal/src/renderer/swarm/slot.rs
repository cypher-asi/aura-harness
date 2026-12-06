//! One slot of SWARM's graph, one fact a line, in the rows the layout
//! gave it (`app::swarm::graph::layout`):
//!
//! ```text
//!  ⠋  R1  rust-engineer
//!     working
//!     ← LE · Footer · building 2/5
//! ```
//!
//! The icon sits in the list rows' icon column: a one-column dot or
//! spinner carries the mark a front end that draws icons centres it
//! across the column by (`components::ICON_MARK`), as list rows do, and
//! the words start after the column and its gap. Then the code and the
//! agent, the state's word in its color, and what the slot does, wrapped
//! as the layout wrapped it.

use super::node::node_line;
use super::pen::{columns, fit, Pen};
use crate::app::swarm::graph::model::{Slot, SlotFill, SlotState};
use crate::app::swarm::graph::text::{self, CODE_GAP, ICON_AT, WORDS_AT};
use crate::components::{StatusDot, StatusIcon, ICON_MARK};
use crate::design::ICON_COLUMNS;
use crate::{App, Theme};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

/// Draw `slot` in the canvas rectangle `rect`, inside its box's border,
/// its detail wrapped to `detail`.
pub(super) fn draw_slot(
    buf: &mut Buffer,
    pen: Pen,
    (slot, rect, detail): (&Slot, Rect, &[String]),
    app: &App,
    theme: &Theme,
) {
    let indent = text::indent_of(slot);
    let icon_x = rect.x.saturating_add(ICON_AT + indent);
    let words_x = rect.x.saturating_add(WORDS_AT + indent);
    let room = rect.right().saturating_sub(1).saturating_sub(words_x);
    let icon = slot_icon(app, slot, theme).hosted(app.host_icons());
    let mut icon_style = Style::default().fg(icon.color());
    if icon.is_centred() {
        icon_style = icon_style.underline_color(ICON_MARK);
    }
    let icon_room = u16::try_from(ICON_COLUMNS).unwrap_or(u16::MAX);
    pen.write(buf, (icon_x, rect.y), (icon.glyph(), icon_room), icon_style);
    draw_head(buf, pen, (slot, words_x, rect.y), room, theme);
    let mut y = rect.y.saturating_add(1);
    let word = slot.said();
    if !word.is_empty() {
        let word = fit(word, room);
        pen.write(
            buf,
            (words_x, y),
            (&word, room),
            word_style(slot.state, theme),
        );
        y = y.saturating_add(1);
    }
    let style = Style::default().fg(detail_color(app, slot, theme));
    for line in detail {
        pen.write(buf, (words_x, y), (line, room), style);
        y = y.saturating_add(1);
    }
}

/// A slot's code and agent from canvas cell `(x, y)` on, in `room`
/// columns.
fn draw_head(
    buf: &mut Buffer,
    pen: Pen,
    (slot, x, y): (&Slot, u16, u16),
    room: u16,
    theme: &Theme,
) {
    let (code, who) = text::head(slot);
    let primary = Style::default().fg(theme.colors.list_primary);
    let mut used = pen.write(buf, (x, y), (&fit(code, room), room), primary);
    if !code.is_empty() && !who.is_empty() {
        let gap = room.saturating_sub(used).min(columns(CODE_GAP));
        used += pen.write(buf, (x + used, y), (CODE_GAP, gap), primary);
    }
    let left = room.saturating_sub(used);
    let muted = Style::default().fg(theme.colors.muted);
    pen.write(buf, (x + used, y), (&fit(who, left), left), muted);
}

/// The color of what a slot does: an agent's as its list row's; why the
/// target is broken or held in the color of that; else muted.
fn detail_color(app: &App, slot: &Slot, theme: &Theme) -> Color {
    match &slot.fill {
        SlotFill::Node(node) => (app.swarm().tree().nodes.get(*node))
            .and_then(|node| node_line(app, node, theme))
            .map_or(theme.colors.muted, |(_, color)| color),
        SlotFill::Target { .. } => match slot.state {
            SlotState::Failed => crate::renderer::failure_color(theme),
            SlotState::Held => theme.colors.warning,
            _ => theme.colors.muted,
        },
        SlotFill::Runner { .. }
        | SlotFill::Entry { .. }
        | SlotFill::Note { .. }
        | SlotFill::Empty => theme.colors.muted,
    }
}

/// A slot's icon: the spinner while its agent works or starts, else its
/// dot.
fn slot_icon(app: &App, slot: &Slot, theme: &Theme) -> StatusIcon {
    let dot = |dot: StatusDot| StatusIcon::new(dot.glyph(), dot.color(theme));
    match slot.state {
        SlotState::Working | SlotState::Starting => {
            let key = match &slot.fill {
                SlotFill::Node(node) => (app.swarm().tree().nodes.get(*node))
                    .map_or(slot.code.as_str(), |node| node.id.as_str()),
                _ => slot.code.as_str(),
            };
            StatusIcon::new(app.spinner_char_for(key), theme.colors.muted)
        }
        SlotState::Held => StatusIcon::new(StatusDot::Waiting.glyph(), theme.colors.warning),
        SlotState::Failed => dot(StatusDot::Failed),
        SlotState::Idle => dot(StatusDot::Waiting),
        SlotState::Landed => dot(StatusDot::Ok),
        SlotState::Empty => dot(StatusDot::Off),
    }
}

/// The color of a state's word.
fn word_style(state: SlotState, theme: &Theme) -> Style {
    let color = match state {
        SlotState::Working => theme.colors.success,
        SlotState::Starting => theme.colors.list_secondary,
        SlotState::Held => theme.colors.warning,
        SlotState::Failed => crate::renderer::failure_color(theme),
        SlotState::Idle | SlotState::Landed | SlotState::Empty => theme.colors.muted,
    };
    Style::default().fg(color)
}
