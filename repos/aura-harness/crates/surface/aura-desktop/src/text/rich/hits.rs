//! Finding text in a laid out paragraph: the place of a byte, the byte
//! and the span at a point.

use super::{LaidSpan, RichLayout, RichLine};

impl RichLayout {
    /// The line the text at `byte` is on, and how far from the line's
    /// left the caret before it goes. A byte where a line wraps is at
    /// the start of the next line.
    pub fn caret(&self, byte: usize) -> (usize, f32) {
        let index = self
            .lines
            .partition_point(|line| line.bytes.start <= byte)
            .saturating_sub(1);
        let Some(line) = self.lines.get(index) else {
            return (0, 0.0);
        };
        let glyphs = self.line_glyphs(line);
        for glyph in glyphs {
            if byte <= glyph.start {
                return (index, glyph.x);
            }
            if byte < glyph.end {
                // Inside a cluster, such as a ligature: the share of its
                // width the bytes before take
                let share = ratio(byte - glyph.start, glyph.end - glyph.start);
                return (index, glyph.x + glyph.w * share);
            }
        }
        (index, glyphs.last().map_or(0.0, |glyph| glyph.x + glyph.w))
    }

    /// The line at `y` from the paragraph's top, the first or last one
    /// above or below it.
    pub fn line_at(&self, y: f32) -> Option<&RichLine> {
        let index = self
            .lines
            .partition_point(|line| line.top + line.height <= y);
        self.lines.get(index).or_else(|| self.lines.last())
    }

    /// The byte a caret at `(x, y)` goes before: the nearer edge of the
    /// glyph under the point.
    pub fn byte_at(&self, x: f32, y: f32) -> usize {
        let Some(line) = self.line_at(y) else {
            return 0;
        };
        let glyphs = self.line_glyphs(line);
        for glyph in glyphs {
            if x < glyph.x + glyph.w / 2.0 {
                return glyph.start;
            }
        }
        glyphs.last().map_or(line.bytes.start, |glyph| glyph.end)
    }

    /// The span of the glyph at `(x, y)`, if a glyph is there.
    pub fn span_at(&self, x: f32, y: f32) -> Option<&LaidSpan> {
        let line = self
            .lines
            .iter()
            .find(|line| y >= line.top && y < line.top + line.height)?;
        let glyph = self
            .line_glyphs(line)
            .iter()
            .find(|glyph| x >= glyph.x && x < glyph.x + glyph.w)?;
        self.spans.get(glyph.metadata)
    }

    /// The link at `(x, y)`, if the text there is one.
    pub fn link_at(&self, x: f32, y: f32) -> Option<usize> {
        self.span_at(x, y).and_then(|span| span.link)
    }
}

/// `part` of `whole` as a fraction. Clusters are a few bytes long.
fn ratio(part: usize, whole: usize) -> f32 {
    let small = |n: usize| f32::from(u16::try_from(n).unwrap_or(u16::MAX));
    small(part) / small(whole).max(1.0)
}
