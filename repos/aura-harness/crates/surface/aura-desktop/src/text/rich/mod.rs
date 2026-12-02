//! Rich text: a paragraph of spans in several faces, wrapped to a width
//! in pixels.
//!
//! The native chat lays its prose out here: regular, bold and italic
//! text, inline code, links and agent codes in one paragraph, wrapped by
//! cosmic-text at word boundaries (inside a word only when the word alone
//! is wider than the line). Each glyph keeps the byte range of its
//! cluster in the paragraph's text and the index of the span it came
//! from, so a point on screen finds its text (hits, selection) and a byte
//! finds its place (the caret, selection rectangles).
//!
//! Layout needs only a [`Measurer`], so it runs on any thread.
//!
//! Positions assume left-to-right lines. A right-to-left line is shaped
//! and drawn as cosmic-text lays it out, but finding a byte or a point
//! in it walks its glyphs as if they ran left to right.

use super::{Face, Measurer};
use cosmic_text::{Buffer, LayoutGlyph, LayoutRun, LineIter, Metrics, Shaping, Wrap};
use std::ops::Range;

/// One stretch of a paragraph in one face and color.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RichSpan<'a> {
    pub text: &'a str,
    pub face: Face,
    pub color: [u8; 4],
    /// The link it belongs to, by its index in the block, if any
    pub link: Option<usize>,
}

/// The size text is set at and the width it wraps to, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RichMetrics {
    pub size: f32,
    pub line_height: f32,
    /// Lines wrap past this; `f32::INFINITY` keeps each line whole
    pub width: f32,
}

/// A span as laid out: where its text is in the paragraph.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidSpan {
    pub bytes: Range<usize>,
    pub face: Face,
    pub color: [u8; 4],
    pub link: Option<usize>,
}

/// One line on screen of a laid out paragraph.
#[derive(Debug, Clone, PartialEq)]
pub struct RichLine {
    /// From the paragraph's top to the line's top
    pub top: f32,
    /// From the paragraph's top to the line's baseline
    pub baseline: f32,
    pub height: f32,
    pub width: f32,
    /// Its glyphs, in [`RichLayout::glyphs`]
    pub glyphs: Range<usize>,
    /// Its text: up to where the next line starts when a line wraps, so
    /// the lines of a paragraph cover its text with no gaps
    pub bytes: Range<usize>,
}

/// A paragraph of spans laid out in lines.
#[derive(Debug, Clone)]
pub struct RichLayout {
    /// The spans' text, one after the other
    pub text: String,
    pub spans: Vec<LaidSpan>,
    /// Every line's glyphs, line after line. A glyph's `start` and `end`
    /// are bytes of [`Self::text`] and its `metadata` the index of its
    /// span.
    pub glyphs: Vec<LayoutGlyph>,
    /// At least one, even for no text
    pub lines: Vec<RichLine>,
    /// The widest line
    pub width: f32,
    pub height: f32,
}

impl Measurer {
    /// `spans` as one paragraph, wrapped to `metrics.width`.
    pub fn rich(&mut self, spans: &[RichSpan<'_>], metrics: RichMetrics) -> RichLayout {
        let buffer = self.rich_buffer(spans, metrics);
        RichLayout::from_buffer(&buffer, spans)
    }

    fn rich_buffer(&mut self, spans: &[RichSpan<'_>], metrics: RichMetrics) -> Buffer {
        let fonts = &mut self.fonts;
        let line_height = metrics.line_height.max(f32::MIN_POSITIVE);
        let mut buffer = Buffer::new(fonts, Metrics::new(metrics.size, line_height));
        buffer.set_size(fonts, Some(metrics.width.max(1.0)), Some(f32::INFINITY));
        buffer.set_wrap(fonts, Wrap::WordOrGlyph);
        let default = spans.first().map_or(Face::mono(false), |span| span.face);
        let attributed = spans
            .iter()
            .enumerate()
            .map(|(index, span)| (span.text, span.face.attrs().metadata(index)));
        buffer.set_rich_text(fonts, attributed, &default.attrs(), Shaping::Advanced, None);
        buffer.shape_until_scroll(fonts, false);
        buffer
    }
}

impl RichLayout {
    fn from_buffer(buffer: &Buffer, spans: &[RichSpan<'_>]) -> Self {
        let mut text = String::with_capacity(spans.iter().map(|span| span.text.len()).sum());
        let mut laid = Vec::with_capacity(spans.len());
        for span in spans {
            let start = text.len();
            text.push_str(span.text);
            laid.push(LaidSpan {
                bytes: start..text.len(),
                face: span.face,
                color: span.color,
                link: span.link,
            });
        }
        // The lines cosmic-text broke the text into, as it breaks them.
        let paragraphs: Vec<Range<usize>> = LineIter::new(&text).map(|(range, _)| range).collect();
        let end = text.len();
        let mut layout = Self {
            text,
            spans: laid,
            glyphs: Vec::new(),
            lines: Vec::new(),
            width: 0.0,
            height: 0.0,
        };
        for run in buffer.layout_runs() {
            let paragraph = paragraphs.get(run.line_i).cloned().unwrap_or(end..end);
            layout.push_line(&run, paragraph);
        }
        layout.close_lines();
        layout
    }

    /// Add `run`, a line of the text line `paragraph`, its glyphs moved
    /// from bytes of that line to bytes of the whole text.
    fn push_line(&mut self, run: &LayoutRun<'_>, paragraph: Range<usize>) {
        let first = self.glyphs.len();
        self.glyphs.extend(run.glyphs.iter().map(|glyph| {
            let mut glyph = glyph.clone();
            glyph.start += paragraph.start;
            glyph.end += paragraph.start;
            glyph
        }));
        let glyphs = first..self.glyphs.len();
        let start = self.glyphs[glyphs.clone()]
            .iter()
            .map(|glyph| glyph.start)
            .min()
            .unwrap_or(paragraph.start);
        self.lines.push(RichLine {
            top: run.line_top,
            baseline: run.line_y,
            height: run.line_height,
            width: run.line_w,
            glyphs,
            // Until `close_lines`: the end of its text line
            bytes: start..paragraph.end,
        });
        self.width = self.width.max(run.line_w);
        self.height = self.height.max(run.line_top + run.line_height);
    }

    /// End each line that wraps where the next one starts. Two lines of
    /// one text line share its end; lines of different text lines never
    /// do, as a line break lies between them.
    fn close_lines(&mut self) {
        for at in 1..self.lines.len() {
            let next = self.lines[at].bytes.clone();
            let line = &mut self.lines[at - 1];
            if line.bytes.end == next.end {
                line.bytes.end = next.start;
            }
        }
        if self.lines.is_empty() {
            self.lines.push(RichLine {
                top: 0.0,
                baseline: 0.0,
                height: 0.0,
                width: 0.0,
                glyphs: 0..0,
                bytes: 0..self.text.len(),
            });
        }
    }

    /// The glyphs of `line`.
    pub fn line_glyphs(&self, line: &RichLine) -> &[LayoutGlyph] {
        self.glyphs.get(line.glyphs.clone()).unwrap_or(&[])
    }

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

#[cfg(test)]
mod tests;
