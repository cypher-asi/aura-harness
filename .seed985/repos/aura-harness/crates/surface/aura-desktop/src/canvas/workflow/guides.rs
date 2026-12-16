//! The lines a dragged node snapped to (`aura_ui_terminal::canvas::snap`),
//! drawn while it is held: one line wide in the accent, along a border
//! or a centre the card shares with others, from the first card on it to
//! the end of the last. They are drawn under the cards, so they show in
//! the gaps between them.

use super::Pen;
use crate::zui_paint::solid;

impl Pen<'_, '_> {
    /// The held node's guides.
    pub(super) fn guides(&mut self) {
        let editor = self.canvas.hosted.editor;
        let color = self.canvas.colors.primary;
        let width = self.line();
        let half = (width / 2.0).floor();
        for guide in editor.guides() {
            let rect = if guide.vertical {
                let x = self.x(guide.line).round() - half;
                let (top, bottom) = (self.y(guide.from).round(), self.y(guide.to).round());
                (x, top, width, bottom - top)
            } else {
                let y = self.y(guide.line).round() - half;
                let (left, right) = (self.x(guide.from).round(), self.x(guide.to).round());
                (left, y, right - left, width)
            };
            solid(&mut self.out.under, rect, color, 0.0);
        }
    }
}
