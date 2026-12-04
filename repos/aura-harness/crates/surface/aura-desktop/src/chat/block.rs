//! One block of the chat as quads, its top at 0.
//!
//! Text is laid out with [`ChatLayouts`], one layout per element, and
//! written into the atlas. Rows the terminal laid out in cells (steps,
//! diffs, shell runs, the working line) are painted with the grid's own
//! brush, so they keep their columns.

use super::attach;
use super::hits::{Spot, SpotKind};
use super::layout::{content_of, ChatLayouts, ElementId, LayoutKey};
use super::look::{plain, rich_spans, ChatColors, Spacing, SANS};
use crate::geom::Point;
use crate::grid::{Metrics, Palette};
use crate::scene::{Layers, Quad};
use crate::text::{Family, RichLayout, RichMetrics, RichSpan, TextSystem};
use aura_ui_terminal::view::chat::{BlockRole, ChatBlock, Element, Span};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use std::sync::Arc;

/// What every block is painted with.
pub struct Pen<'a> {
    pub text: &'a mut TextSystem,
    pub layouts: &'a mut ChatLayouts,
    pub metrics: Metrics,
    pub palette: Palette,
    pub colors: ChatColors,
    pub space: Spacing,
    /// Left edge of the text, in pixels
    pub left: f32,
    /// How wide the text may be
    pub width: f32,
    /// Thumbnails of the images sent
    pub thumbs: &'a mut super::thumbs::Thumbs,
}

/// A block painted, its top at 0.
#[derive(Debug, Default)]
pub struct Painted {
    pub layers: Layers,
    pub height: f32,
    /// What the pointer can reach in it
    pub spots: Vec<Spot>,
    /// Where each element's quads and spots begin, and one past the last
    pub starts: Vec<ElementStart>,
}

/// Where an element begins in its block's [`Painted`]: the quads and
/// spots painted before it, and its top. An element adds its quads and
/// spots after its start, never before it: an element's revision kept
/// ([`Pen::block`]) and the elements drawn on screen
/// ([`Painted::lowered_into`]) are cut at these indices.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ElementStart {
    pub(super) under: usize,
    pub(super) over: usize,
    pub(super) spots: usize,
    pub(super) y: f32,
}

impl Painted {
    /// Add the quads of the elements that reach between `body`'s top and
    /// bottom, `top` pixels lower, the block's top at `top` in the body.
    /// All of them when it is not known where each element begins (a
    /// user's band goes before the first).
    pub fn lowered_into(&self, top: i32, (above, below): (f32, f32), out: &mut Layers) {
        let (under, over) = (&self.layers.under, &self.layers.over);
        let whole = self
            .starts
            .last()
            .is_none_or(|end| (end.under, end.over) != (under.len(), over.len()));
        #[allow(clippy::cast_precision_loss)]
        let (from, to) = (above - top as f32, below - top as f32);
        // An element ends where the next begins; one more each side for
        // what it draws past its edges.
        let first = self.starts.partition_point(|start| start.y <= from);
        let last = self.starts.partition_point(|start| start.y < to) + 1;
        let starts = (self.starts.get(first.saturating_sub(2)))
            .zip(
                self.starts
                    .get(last.min(self.starts.len().saturating_sub(1))),
            )
            .filter(|_| !whole);
        let lowered = |quad: &Quad| quad.lowered(top);
        match starts {
            Some((first, last)) => {
                let (under, over) = (
                    under.get(first.under..last.under).unwrap_or_default(),
                    over.get(first.over..last.over).unwrap_or_default(),
                );
                out.under.extend(under.iter().map(lowered));
                out.over.extend(over.iter().map(lowered));
            }
            None => out.extend_lowered(&self.layers, top),
        }
    }
}

/// Paints the elements of one block one under the other.
pub(super) struct Cursor<'p, 'a> {
    pub(super) pen: &'p mut Pen<'a>,
    pub(super) block: &'p ChatBlock,
    pub(super) out: Layers,
    /// Where the next element goes, from the block's top
    pub(super) y: f32,
    /// The element being painted
    pub(super) index: usize,
    pub(super) spots: Vec<Spot>,
}

impl Pen<'_> {
    /// `block` painted, keeping what `before` painted of an earlier
    /// revision for the elements the two share from the start, and how
    /// many elements were painted anew. An element's quads depend on
    /// itself and on where the ones before it end, so only the elements
    /// from the first that differs are painted again: while a reply
    /// streams, its open end (phase 8 of `docs/desktop-native-chat.md`).
    /// A user's block is painted whole, as its band is sized to it. The
    /// user's text keeps the column's width, so it wraps where the grid's
    /// rows do, and its band reaches `space.pad` out past the column on
    /// each side, as the grid's frame reaches two cells out from the
    /// text.
    pub fn block(
        &mut self,
        block: &ChatBlock,
        before: Option<(Arc<ChatBlock>, Painted)>,
    ) -> (Painted, usize) {
        let user = block.role == BlockRole::User;
        let inset = if user { self.space.pad } else { 0.0 };
        let kept = (before.filter(|(old, _)| !user && old.role == block.role))
            .and_then(|(old, painted)| kept_part(&old, painted, block));
        let (first, y, mut painted) = kept.unwrap_or((0, inset / 2.0, Painted::default()));
        let mut cursor = Cursor {
            pen: self,
            block,
            out: std::mem::take(&mut painted.layers),
            y,
            index: first,
            spots: std::mem::take(&mut painted.spots),
        };
        let mut starts = painted.starts;
        for (index, element) in block.elements.iter().enumerate().skip(first) {
            starts.push(cursor.start());
            cursor.element(index, element);
        }
        starts.push(cursor.start());
        let height = (cursor.y + inset / 2.0).ceil();
        let (spots, mut layers) = (cursor.spots, cursor.out);
        if user {
            layers.under.splice(0..0, self.band(height));
        }
        let anew = block.elements.len().saturating_sub(first);
        let painted = Painted {
            layers,
            height,
            spots,
            starts,
        };
        (painted, anew)
    }

    /// The band under a user's block `height` pixels tall, reaching
    /// `space.pad` out past the column on each side.
    fn band(&self, height: f32) -> Option<Quad> {
        let pad = self.space.pad;
        let (left, right) = (self.left - pad, self.left + self.width + pad);
        let band = Quad::solid(left, 0.0, right, height, self.colors.surface);
        band.map(|band| band.rounded(6))
    }

    /// Rows laid out in cells, painted with the grid's brush from `y`.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn mono(&mut self, lines: &[Line<'static>], y: f32, out: &mut Layers) -> f32 {
        let cols = (self.width / self.space.cell_w)
            .floor()
            .clamp(1.0, f32::from(u16::MAX)) as u16;
        let mut row_y = y;
        for line in lines {
            let mut buffer = Buffer::empty(Rect::new(0, 0, cols, 1));
            buffer.set_line(0, 0, line, cols);
            let mut row = Layers::default();
            crate::paint::paint_cells(
                self.text,
                (self.metrics, self.palette),
                self.left,
                &buffer.content,
                &mut row,
            );
            #[allow(clippy::cast_possible_truncation)]
            out.extend_lowered(&row, row_y.round() as i32);
            row_y += self.space.cell_h;
        }
        row_y - y
    }
}

impl Cursor<'_, '_> {
    /// Where the next element begins.
    fn start(&self) -> ElementStart {
        ElementStart {
            under: self.out.under.len(),
            over: self.out.over.len(),
            spots: self.spots.len(),
            y: self.y,
        }
    }

    fn element(&mut self, index: usize, element: &Element) {
        self.index = index;
        let colors = self.pen.colors;
        let default = if self.block.role == BlockRole::User {
            colors.fg
        } else {
            colors.text
        };
        match element {
            Element::Header { sender, at_ms } => {
                let text = header_text(sender, *at_ms);
                self.prose(0, &[plain(&text, SANS, colors.muted)], 0.0);
            }
            Element::Paragraph(spans) => self.prose(0, &rich_spans(spans, default), 0.0),
            Element::Heading { spans, .. } => {
                let mut rich = rich_spans(spans, colors.text);
                for span in &mut rich {
                    span.face.bold = true;
                }
                self.prose(0, &rich, 0.0);
            }
            Element::List {
                marker,
                depth,
                task,
                spans,
            } => {
                self.list((marker, *depth, *task), &rich_spans(spans, default));
            }
            Element::Quote { depth, spans } => {
                self.quote(*depth, &rich_spans(spans, default));
            }
            Element::Rule => self.rule(),
            Element::Space => self.y += self.pen.space.line,
            Element::Code(code) => self.code(code),
            Element::Table(table) => self.table(table),
            Element::Attachments(items) => {
                let at = (self.y, &mut self.out, &mut self.spots);
                self.y += attach::paint(self.pen, items, at);
            }
            Element::Notice(spans) => self.marked(NOTICE_MARK, spans, colors.muted),
            Element::Error(spans) => self.marked(ERROR_MARK, spans, colors.error),
            Element::Meta(meta) => {
                self.y += self.pen.space.line / 2.0;
                self.prose(0, &[plain(meta, SANS, colors.muted)], 0.0);
            }
            Element::Mono(lines) => self.mono_rows(lines),
            Element::PlanCard(card) => self.plan_card(card),
        }
    }

    /// Rows laid out in cells, through the grid's brush.
    fn mono_rows(&mut self, lines: &[Line<'static>]) {
        self.toggle_spot(lines);
        self.row_copy_spots();
        self.cells_spots(lines);
        let mut out = std::mem::take(&mut self.out);
        self.y += self.pen.mono(lines, self.y, &mut out);
        self.out = out;
    }

    /// The first of a block of steps' `lines` opens or closes them.
    fn toggle_spot(&mut self, lines: &[Line<'static>]) {
        if self.block.role == BlockRole::Rows && !lines.is_empty() {
            let (left, y) = (self.pen.left, self.y);
            self.spots.push(Spot {
                rect: [left, y, left + self.pen.width, y + self.pen.space.cell_h],
                kind: SpotKind::Toggle,
            });
        }
    }

    /// Each of a run of `lines` laid out in cells, for selecting by
    /// column: the row's text, its end trimmed as copying trims it.
    fn cells_spots(&mut self, lines: &[Line<'static>]) {
        let (left, width, row) = (self.pen.left, self.pen.width, self.pen.space.cell_h);
        for (part, line) in lines.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = self.y + row * part as f32;
            self.spots.push(Spot {
                rect: [left, y, left + width, y + row],
                kind: SpotKind::Cells {
                    element: self.index,
                    part,
                    text: Arc::from(crate::chat::select::line_text(line)),
                    cell: self.pen.space.cell_w,
                },
            });
        }
    }

    /// The layout of text `part` of the element being painted from
    /// `spans`, in `metrics`.
    pub(super) fn lay(
        &mut self,
        part: usize,
        spans: &[RichSpan<'_>],
        metrics: RichMetrics,
    ) -> Arc<RichLayout> {
        let element = ElementId {
            block: self.block.id,
            content: content_of(spans),
            bytes: spans.iter().map(|span| span.text.len()).sum(),
            element: self.index,
            part,
        };
        let key = LayoutKey::new(element, metrics, 0);
        self.pen.layouts.layout(key, || spans.to_vec())
    }

    /// Write `layout` at `x` from the left edge, on the next line, as
    /// text `part` of the element, which a selection can reach unless it
    /// is `None` (a code block's language).
    pub(super) fn write(&mut self, layout: &Arc<RichLayout>, x: f32, part: Option<usize>) -> f32 {
        let at = Point::new(self.pen.left + x, self.y);
        self.code_shades(layout, at);
        self.pen.text.write_rich(&mut self.out.over, layout, at);
        if let Some(part) = part {
            // As wide as the line it may wrap to, so a press right of
            // a short line still lands on its end.
            let width = layout.width.max(self.pen.width - x);
            self.spots.push(Spot {
                rect: [at.x, at.y, at.x + width, at.y + layout.height],
                kind: SpotKind::Text {
                    element: self.index,
                    part,
                    layout: Arc::clone(layout),
                },
            });
        }
        layout.height.max(self.pen.space.line)
    }

    /// The shade behind each stretch of inline code.
    fn code_shades(&mut self, layout: &RichLayout, at: Point) {
        for line in &layout.lines {
            let mut run: Option<(f32, f32)> = None;
            let code = |glyph: &cosmic_text::LayoutGlyph| {
                layout
                    .spans
                    .get(glyph.metadata)
                    .is_some_and(|span| span.face.family == Family::Mono)
            };
            for glyph in layout.line_glyphs(line).iter().filter(|glyph| code(glyph)) {
                let (left, right) = run.get_or_insert((glyph.x, glyph.x + glyph.w));
                *left = left.min(glyph.x);
                *right = right.max(glyph.x + glyph.w);
            }
            if let Some((left, right)) = run {
                let (x0, x1) = (at.x + left - 2.0, at.x + right + 2.0);
                let (y0, y1) = (at.y + line.top + 1.0, at.y + line.top + line.height - 1.0);
                let shade = Quad::solid(x0, y0, x1, y1, self.pen.colors.surface);
                self.out.under.extend(shade.map(|quad| quad.rounded(3)));
            }
        }
    }

    fn prose(&mut self, part: usize, spans: &[RichSpan<'_>], indent: f32) {
        let metrics = self.pen.space.prose((self.pen.width - indent).max(1.0));
        let layout = self.lay(part, spans, metrics);
        self.y += self.write(&layout, indent, Some(part));
    }

    /// A list item: its mark is part 0 and its words part 1.
    fn list(&mut self, (marker, depth, task): (&str, u16, Option<bool>), spans: &[RichSpan<'_>]) {
        let cell = self.pen.space.cell_w;
        let indent = f32::from(depth) * cell * 2.0;
        let mark = list_mark(marker, task);
        let marked = [plain(&mark, SANS, self.pen.colors.muted)];
        let metrics = self.pen.space.prose(f32::INFINITY);
        let mark = self.lay(0, &marked, metrics);
        let top = self.y;
        self.write(&mark, indent, Some(0));
        // The mark's spot ends where it does, short of the words.
        if let Some(spot) = self.spots.last_mut() {
            spot.rect[2] = spot.rect[0] + mark.width;
        }
        self.y = top;
        let hang = indent + mark.width + cell;
        self.prose(1, spans, hang);
    }

    fn quote(&mut self, depth: u16, spans: &[RichSpan<'_>]) {
        let top = self.y;
        let step = self.pen.space.cell_w * 2.0;
        self.prose(0, spans, f32::from(depth) * step);
        for level in 0..depth {
            let x = self.pen.left + f32::from(level) * step;
            let bar = Quad::solid(x, top, x + 2.0, self.y, self.pen.colors.faint);
            self.out.under.extend(bar);
        }
    }

    fn rule(&mut self) {
        let y = (self.y + self.pen.space.line / 2.0).round();
        let rule = Quad::solid(
            self.pen.left,
            y,
            self.pen.left + self.pen.width,
            y + 1.0,
            self.pen.colors.faint,
        );
        self.out.under.extend(rule);
        self.y += self.pen.space.line;
    }

    /// A line led by `mark`, as notices and errors are.
    fn marked(&mut self, mark: &str, spans: &[Span], color: [u8; 4]) {
        let mut rich = vec![plain(mark, SANS, color)];
        rich.extend(rich_spans(spans, color));
        self.prose(0, &rich, 0.0);
    }
}

/// What `painted`, of `old`, holds of the elements `old` and `block`
/// share from the start: the first element to paint again, its top, and
/// the quads, spots and starts before it. `None` when `painted` does not
/// say where `old`'s elements begin.
fn kept_part(
    old: &ChatBlock,
    mut painted: Painted,
    block: &ChatBlock,
) -> Option<(usize, f32, Painted)> {
    if painted.starts.len() != old.elements.len() + 1 {
        return None;
    }
    let same = (old.elements.iter())
        .zip(&block.elements)
        .take_while(|(old, new)| old == new)
        .count();
    let start = *painted.starts.get(same)?;
    painted.layers.under.truncate(start.under);
    painted.layers.over.truncate(start.over);
    painted.spots.truncate(start.spots);
    painted.starts.truncate(same);
    Some((same, start.y, painted))
}

/// What leads a notice's line, and an error's.
pub(super) const NOTICE_MARK: &str = "* ";
pub(super) const ERROR_MARK: &str = "\u{2717} ";

/// A header's line: `@ CO1 · 14:05`.
pub(super) fn header_text(sender: &str, at_ms: Option<u64>) -> String {
    let when = at_ms.and_then(super::time_of).unwrap_or_default();
    format!("@ {sender}{when}")
}

/// A list item's mark: its marker, and a task's box.
pub(super) fn list_mark(marker: &str, task: Option<bool>) -> String {
    match task {
        Some(true) => format!("{marker} [\u{2713}]"),
        Some(false) => format!("{marker} [ ]"),
        None => marker.to_string(),
    }
}
