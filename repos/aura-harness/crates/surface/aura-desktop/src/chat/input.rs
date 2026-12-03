//! The chat's input box drawn natively (phase 9 of
//! `docs/desktop-native-chat.md`): the rows the App wrapped, each set in
//! the prose face (decision 3) on its grid row, `[image N]`, `[file N]`
//! and `@path` chips shaded, the caret, an IME's text being composed,
//! and the ATTACHED strip's thumbnails as pixels. The box, the `+` and
//! stop buttons, the strip's captions and remove buttons stay in the
//! grid's cells, so their hover and clicks are the App's.

use super::attach::image_quad;
use super::layout::{content_of, ChatLayouts, ElementId, LayoutKey};
use super::look::{plain, ChatColors, Spacing, SANS};
use super::pixels::{clip_into, pixels_of};
use super::select::clamp;
use super::thumbs::Thumbs;
use crate::geom::{Point, Rectangle, Size};
use crate::grid::Metrics;
use crate::scene::{Layers, Quad};
use crate::text::{RichLayout, RichSpan, TextSystem};
use aura_ui_terminal::view::chat::{HostedInput, InputRow, PendingThumb};
use ratatui::layout::Rect;
use std::sync::Arc;

/// The block id the input's layouts are kept under, apart from the
/// chat's blocks.
const INPUT_BLOCK: u64 = u64::MAX;

/// Text an input method is composing, not yet typed: shown at the
/// caret, its own caret `cursor` bytes in.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Preedit {
    pub text: String,
    pub cursor: Option<usize>,
}

/// The input to paint this frame.
#[derive(Clone, Copy)]
pub struct InputCanvas<'a> {
    pub input: &'a HostedInput,
    pub thumbs: &'a [PendingThumb],
    /// The cells of both nothing covers
    pub clip: &'a [Rect],
    /// Whether the caret is in the on half of its blink
    pub caret_on: bool,
    pub preedit: Option<&'a Preedit>,
}

/// What the input was painted as, for the pointer and the input method.
#[derive(Default)]
pub struct InputPainted {
    /// Each row: its left, top, right and bottom, its layout, and the
    /// character of the input it starts at
    rows: Vec<([f32; 4], Arc<RichLayout>, usize)>,
    /// The caret: its left, top and height
    caret: Option<(f32, f32, f32)>,
}

impl InputPainted {
    /// The character of the input a press at `at` puts the cursor before.
    pub fn char_at(&self, at: Point) -> Option<usize> {
        let (rect, layout, start) = (self.rows.iter()).find(|([x0, y0, x1, y1], _, _)| {
            at.y >= *y0 && at.y < *y1 && at.x >= *x0 && at.x < *x1
        })?;
        let byte = layout.byte_at(at.x - rect[0], layout.height / 2.0);
        Some(start + layout.text.get(..byte)?.chars().count())
    }

    /// Row `index` as painted: left, top, right and bottom.
    #[cfg(test)]
    pub fn row(&self, index: usize) -> Option<[f32; 4]> {
        self.rows.get(index).map(|(rect, _, _)| *rect)
    }

    /// The text row `index` was painted with, the text being composed
    /// in it.
    #[cfg(test)]
    pub fn row_text(&self, index: usize) -> Option<&str> {
        self.rows
            .get(index)
            .map(|(_, layout, _)| layout.text.as_str())
    }

    /// Where the caret was painted, for the input method's window: its
    /// top left and size.
    pub fn caret_area(&self) -> Option<(Point, Size)> {
        let (x, y, height) = self.caret?;
        Some((Point::new(x, y), Size::new(1.0, height)))
    }
}

/// What the input is painted with.
pub struct InputPen<'a> {
    pub text: &'a mut TextSystem,
    pub layouts: &'a mut ChatLayouts,
    pub thumbs: &'a mut Thumbs,
    pub metrics: Metrics,
    pub colors: ChatColors,
    pub origin: Point,
}

/// Paint `canvas` into `out`, cut to what nothing covers.
pub fn paint(pen: &mut InputPen<'_>, canvas: &InputCanvas<'_>, out: &mut Layers) -> InputPainted {
    let mut drawn = Layers::default();
    let mut painted = InputPainted::default();
    let space = Spacing::of(&pen.metrics);
    let metrics = pen.metrics;
    let at = (pen.origin, &metrics);
    let [left, top, right, _] = pixels_of(canvas.input.text, at);
    let empty = canvas.input.rows.iter().all(|row| row.spans.is_empty());
    for (index, row) in canvas.input.rows.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let y = top + space.cell_h * index as f32;
        let frame = [left, y, right, y + space.cell_h];
        let laid = paint_row(pen, canvas, (index, row, empty), frame, &mut drawn);
        painted.caret = laid.1.or(painted.caret);
        painted.rows.push((frame, laid.0, row.start));
    }
    for thumb in canvas.thumbs {
        thumbnail(pen, thumb, &mut drawn);
    }
    #[allow(clippy::cast_possible_truncation)]
    let open: Vec<[i32; 4]> = (canvas.clip.iter())
        .map(|rect| pixels_of(*rect, at).map(|edge| edge as i32))
        .collect();
    clip_into(&drawn, &open, out);
    painted
}

/// Row `index` of the input painted in `frame` (left, top, right,
/// bottom): its layout, and the caret's left, top and height if it is on
/// the row.
fn paint_row(
    pen: &mut InputPen<'_>,
    canvas: &InputCanvas<'_>,
    (index, row, empty): (usize, &InputRow, bool),
    [left, y, right, bottom]: [f32; 4],
    drawn: &mut Layers,
) -> (Arc<RichLayout>, Option<(f32, f32, f32)>) {
    let caret = canvas.input.caret.filter(|(at, _)| *at == index);
    let preedit = canvas.preedit.filter(|_| caret.is_some());
    let text = pen.colors.text;
    let mut spans: Vec<RichSpan<'_>> = (row.spans.iter())
        .map(|span| plain(&span.text, SANS, ChatColors::term(span.style.fg, text)))
        .collect();
    let mut chips = row.chips.clone();
    let mut caret_byte = caret.map(|(_, byte)| byte);
    if let (Some(preedit), Some(byte)) = (preedit, caret_byte) {
        spans = with_preedit(&spans, byte, &preedit.text, text);
        let added = preedit.text.len();
        for chip in chips.iter_mut().filter(|chip| chip.start >= byte) {
            *chip = chip.start + added..chip.end + added;
        }
        chips.push(byte..byte + added);
        // Some input methods put their caret past the text they compose.
        let cursor = preedit.cursor.map_or(added, |at| clamp(&preedit.text, at));
        caret_byte = Some(byte + cursor);
    }
    let placeholder = canvas.input.placeholder.as_ref();
    if let Some(placeholder) = placeholder.filter(|_| empty && index == 0 && preedit.is_none()) {
        spans = vec![plain(placeholder, SANS, pen.colors.muted)];
    }
    let layout = lay(pen, index, &spans, Spacing::of(&pen.metrics));
    let origin = Point::new(left, y);
    for chip in &chips {
        shade(&layout, chip.clone(), origin, pen.colors.surface, drawn);
    }
    pen.text.write_rich(&mut drawn.over, &layout, origin);
    // Text composed past the row's end is cut there; the caret, and the
    // input method's window with it, stays in the box.
    let inside = |x: f32| x.min(right - 2.0).max(left);
    let caret = caret_byte.map(|byte| (inside(left + layout.caret(byte).1).round(), y, bottom - y));
    if let Some((x, _, _)) = caret.filter(|_| canvas.caret_on || preedit.is_some()) {
        let bar = Quad::solid(x, y + 2.0, x + 2.0, bottom - 2.0, pen.colors.fg);
        drawn.over.extend(bar);
    }
    (layout, caret)
}

/// `spans` with `preedit` set in at byte `at` of their text.
fn with_preedit<'s>(
    spans: &[RichSpan<'s>],
    at: usize,
    preedit: &'s str,
    color: [u8; 4],
) -> Vec<RichSpan<'s>> {
    let mut out = Vec::with_capacity(spans.len() + 2);
    let mut start = 0;
    let mut placed = false;
    for span in spans {
        let end = start + span.text.len();
        if !placed && at >= start && at <= end {
            let cut = clamp(span.text, at - start);
            let (before, after) = span.text.split_at(cut);
            out.extend((!before.is_empty()).then_some(RichSpan {
                text: before,
                ..*span
            }));
            out.push(plain(preedit, SANS, color));
            out.extend((!after.is_empty()).then_some(RichSpan {
                text: after,
                ..*span
            }));
            placed = true;
        } else {
            out.push(*span);
        }
        start = end;
    }
    if !placed {
        out.push(plain(preedit, SANS, color));
    }
    out
}

/// Row `index` laid out on one line, kept while it reads the same.
fn lay(
    pen: &mut InputPen<'_>,
    index: usize,
    spans: &[RichSpan<'_>],
    space: Spacing,
) -> Arc<RichLayout> {
    let element = ElementId {
        block: INPUT_BLOCK,
        content: content_of(spans),
        bytes: spans.iter().map(|span| span.text.len()).sum(),
        element: index,
        part: 0,
    };
    let key = LayoutKey::new(element, space.prose(f32::INFINITY), 0);
    pen.layouts.layout(key, || spans.to_vec())
}

/// A rounded shade under `bytes` of `layout`, written at `origin`.
fn shade(
    layout: &RichLayout,
    bytes: std::ops::Range<usize>,
    origin: Point,
    color: [u8; 4],
    out: &mut Layers,
) {
    let (x0, x1) = (layout.caret(bytes.start).1, layout.caret(bytes.end).1);
    let Some(line) = layout.lines.first() else {
        return;
    };
    let (y0, y1) = (
        origin.y + line.top + 1.0,
        origin.y + line.top + line.height - 1.0,
    );
    let quad = Quad::solid(origin.x + x0 - 2.0, y0, origin.x + x1 + 2.0, y1, color);
    out.under.extend(quad.map(|quad| quad.rounded(3)));
}

/// A waiting image's thumbnail in its cells, fitted, once decoded.
fn thumbnail(pen: &mut InputPen<'_>, thumb: &PendingThumb, out: &mut Layers) {
    let [x0, y0, x1, y1] = pixels_of(thumb.cells, (pen.origin, &pen.metrics));
    let rect = Rectangle::new(Point::new(x0, y0), Size::new(x1 - x0, y1 - y0));
    let fill = Quad::solid(x0, y0, x1, y1, pen.colors.card);
    out.under.extend(fill.map(|quad| quad.rounded(4)));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let size = (rect.width as u32, rect.height as u32);
    let id = crate::text::hash_of(&("pending", thumb.image.id(), size));
    let image = &thumb.image;
    let Some(decoded) = pen.thumbs.get_by(id, size, || Arc::from(image.bytes())) else {
        return;
    };
    out.over.extend(image_quad(pen.text, id, &decoded, rect));
}
