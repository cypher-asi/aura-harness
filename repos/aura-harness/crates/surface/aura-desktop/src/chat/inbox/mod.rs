//! A message another agent sent through the inbox, in the native chat
//! ([`Element::Inbox`]): Carbon's fold chevron in the icon gray at the
//! left, then its headline as prose, the sender's code in the terminal
//! face, wrapped under its first word rather than cut short. A click
//! anywhere on the headline opens or closes the message
//! ([`SpotKind::Toggle`], so `ChatAction::ToggleGroup`), and the block
//! grows or shrinks with the one fold motion (`chat/fold.rs`). Open, its
//! body follows as the block's next elements, painted as the agent's
//! text.
//!
//! [`Element::Inbox`]: aura_ui_terminal::view::chat::Element::Inbox

use super::block::Cursor;
use super::hits::{Spot, SpotKind};
use super::look::rich_spans;
use crate::geom::Point;
use aura_ui::icon::Icon;
use aura_ui_terminal::view::chat::Span;

#[cfg(test)]
mod tests;

/// Cells between the chevron's square and the headline.
const GAP: f32 = 0.5;

impl Cursor<'_, '_> {
    /// An inbox message's headline `spans`, after its chevron, down while
    /// it is `open`; and the spot that opens or closes it.
    pub(super) fn inbox_row(&mut self, open: bool, spans: &[Span]) {
        let (left, top) = (self.pen.left, self.y);
        let side = self.pen.space.cell_h;
        let icon = if open {
            Icon::FoldOpen
        } else {
            Icon::FoldClosed
        };
        self.chevron(Point::new(left, top), icon);
        let indent = side + self.pen.space.cell_w * GAP;
        self.prose(0, &rich_spans(spans, self.pen.colors.text), indent);
        self.spots.push(Spot {
            rect: [left, top, left + self.pen.width, self.y],
            kind: SpotKind::Toggle,
        });
    }
}
