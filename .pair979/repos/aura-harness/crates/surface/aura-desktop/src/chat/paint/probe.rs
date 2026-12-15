//! What tests ask of the painter about the last frame: where blocks and
//! their spots went, and where to point to reach something.

use super::super::chevron::FoldChevron;
use super::super::hits::{columns_of, ChatHit, Spot, SpotKind};
use super::super::select::{part_text, Mark};
use super::ChatPainter;
use crate::geom::Point;
use aura_ui_terminal::view::chat::ChatDoc;
use std::time::Instant;

impl ChatPainter {
    /// The texts of `doc` painted last frame that show in the body, at
    /// least in part, a line each in reading order: what the chat reads
    /// on screen.
    pub fn shown_text(&self, doc: &ChatDoc) -> String {
        let (body_top, body_bottom) = self.body;
        let mut out = String::new();
        for (id, top) in &self.shown {
            let kept = self.blocks.get(id);
            let block = doc.blocks.iter().find(|block| block.id == *id);
            let (Some(kept), Some(block)) = (kept, block) else {
                continue;
            };
            for spot in &kept.painted.spots {
                let Some((element, part)) = spot.kind.text_part() else {
                    continue;
                };
                let (y0, y1) = (top + spot.rect[1], top + spot.rect[3]);
                if y1 <= body_top || y0 >= body_bottom {
                    continue;
                }
                if let Some(text) = part_text(block, element, part) {
                    out.push_str(&text);
                    out.push('\n');
                }
            }
        }
        out
    }

    /// Each block on screen as last painted, and its spots.
    pub fn painted_spots(&self) -> Vec<(u64, &[Spot])> {
        (self.shown.iter())
            .filter_map(|(id, _)| Some((*id, self.blocks.get(id)?.painted.spots.as_slice())))
            .collect()
    }

    /// A point of the window a press at would put the caret before
    /// `mark`, as last painted.
    pub fn point_of(&self, mark: Mark) -> Option<Point> {
        let top = self
            .shown
            .iter()
            .find(|(id, _)| *id == mark.block)?
            .1
            .round();
        let kept = self.blocks.get(&mark.block)?;
        let spot = (kept.painted.spots.iter())
            .find(|spot| spot.kind.text_part() == Some((mark.element, mark.part)))?;
        let (x0, y0) = (spot.text_left(), spot.rect[1]);
        let (x, y) = match &spot.kind {
            SpotKind::Text { layout, .. } => {
                let (line, x) = layout.caret(mark.byte);
                let line = layout.lines.get(line)?;
                (x, line.top + line.height / 2.0)
            }
            SpotKind::Cells { text, cell, .. } => {
                let columns = columns_of(text.get(..mark.byte)?);
                (columns * cell, (spot.rect[3] - y0) / 2.0)
            }
            _ => return None,
        };
        Some(Point::new(x0 + x + 0.5, top + y0 + y))
    }

    /// The top of block `id` as last painted, in the window.
    pub fn top_of(&self, id: u64) -> Option<f32> {
        (self.shown.iter()).find_map(|(shown, top)| (*shown == id).then_some(*top))
    }

    /// The bottom of block `id` as last painted, in the window.
    pub fn bottom_of(&self, id: u64) -> Option<f32> {
        Some(self.top_of(id)? + self.blocks.get(&id)?.painted.height)
    }

    /// The pixel-drawn fold chevron of block `id` as last painted, and
    /// the block's top in the window.
    pub fn chevron_of(&self, id: u64) -> Option<(FoldChevron, f32)> {
        Some((self.blocks.get(&id)?.painted.chevron?, self.top_of(id)?))
    }

    /// The bottom of block `id` as drawn at `now`, part way through a
    /// fold of it.
    pub fn drawn_bottom_of(&self, id: u64, now: Instant) -> Option<f32> {
        let painted = &self.blocks.get(&id)?.painted;
        Some(self.top_of(id)? + self.folds.height(id, painted.height, now))
    }

    /// A point of the window on the tail's row that opens or folds the
    /// running thought, as last painted.
    pub fn thought_point(&self) -> Option<Point> {
        self.tail.thought.point()
    }

    /// A point of the window on the working line while it opens or folds
    /// the running tool call, as last painted.
    pub fn tool_point(&self) -> Option<Point> {
        self.tail.tool.point()
    }

    /// The top and bottom of the live tail as last painted, in the
    /// window; `None` when it was not painted.
    pub const fn tail_band(&self) -> Option<(f32, f32)> {
        self.tail.band
    }

    /// A point of the window where `want` is under the pointer, scanning
    /// what was painted two pixels at a time.
    pub fn find(&self, want: impl Fn(&ChatHit) -> bool) -> Option<Point> {
        for (id, top) in &self.shown {
            let kept = self.blocks.get(id)?;
            for spot in &kept.painted.spots {
                let [x0, y0, x1, y1] = spot.rect;
                let mut y = top.round() + y0 + 1.0;
                while y < top.round() + y1 {
                    let mut x = x0 + 1.0;
                    while x < x1 {
                        let at = Point::new(x, y);
                        if self.hit(at).as_ref().is_some_and(&want) {
                            return Some(at);
                        }
                        x += 2.0;
                    }
                    y += 2.0;
                }
            }
        }
        None
    }
}
