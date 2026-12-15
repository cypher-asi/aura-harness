//! A notice from the harness, painted (`docs/design-system.md`,
//! **Notice line**): its kind's label at the text's left edge, as a list
//! item's mark is, then its lines, each wrapped and hung under the first
//! line's words. There is no `* ` before it. The doc gives the colors:
//! the label `secondary`, the words `muted`, the facts terminal text.

use super::block::Cursor;
use super::look::rich_spans;
use aura_ui_terminal::view::chat::NoticeView;

/// Cells between a notice's label and its words, as the grid leaves.
const LABEL_GAP_CELLS: f32 = 2.0;

impl Cursor<'_, '_> {
    /// `view` painted: its label is text part 0, its lines parts 1 on.
    pub(super) fn notice(&mut self, view: &NoticeView) {
        let muted = self.pen.colors.muted;
        let top = self.y;
        let mut bottom = top;
        let hang = match &view.label {
            Some(label) => {
                let spans = rich_spans(std::slice::from_ref(label), muted);
                let metrics = self.pen.space.message(f32::INFINITY);
                let layout = self.lay(0, &spans, metrics);
                bottom += self.write(&layout, 0.0, Some(0));
                // The label's spot ends where it does, short of the words.
                if let Some(spot) = self.spots.last_mut() {
                    spot.rect[2] = spot.rect[0] + layout.width;
                }
                layout.width + self.pen.space.cell_w * LABEL_GAP_CELLS
            }
            None => 0.0,
        };
        self.y = top;
        for (at, line) in view.lines.iter().enumerate() {
            self.prose(at + 1, &rich_spans(line, muted), hang);
        }
        self.y = self.y.max(bottom);
    }
}
