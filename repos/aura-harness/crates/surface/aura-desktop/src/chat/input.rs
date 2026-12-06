//! The chat's input box drawn natively (phase 9 of
//! `docs/desktop-native-chat.md`): the rows the App wrapped, each set in
//! the prose face (decision 3) on its grid row, or in the terminal's own
//! face at the TERMINAL tab's prompt (decision 28), `[image N]`, `[file N]`
//! and `@path` chips shaded (an attachment token in the accent, the
//! App's colour for it), the selection filled with the accent as the
//! chat's is, the caret, an IME's text being composed,
//! and the ATTACHED strip's thumbnails as pixels. The box, the `+` and
//! stop buttons, the strip's captions and remove buttons stay in the
//! grid's cells, so their hover and clicks are the App's.

use super::attach::image_quad;
use super::layout::{content_of, ChatLayouts, ElementId, LayoutKey};
use super::look::{plain, ChatColors, Spacing, TypedLook};
use super::pixels::{clip_into, pixels_of};
use super::select::ink_selected;
use super::thumbs::Thumbs;
use crate::geom::{Point, Rectangle, Size};
use crate::grid::Metrics;
use crate::scene::Layers;
use crate::text::{RichLayout, RichMetrics, RichSpan, TextSystem};
use crate::zui_paint;
use aura_ui_terminal::view::chat::{HostedInput, InputRow, PendingThumb};
use aura_ui_terminal::InputDragPoint;
use ratatui::layout::Rect;
use std::ops::Range;
use std::sync::Arc;

/// The block id the input's layouts are kept under, apart from the
/// chat's blocks.
const INPUT_BLOCK: u64 = u64::MAX;

/// Text an input method is composing, not yet typed, its own caret
/// `cursor` bytes in. The App wraps it with the typed text
/// (`App::set_input_composing`), and its rows say where it is.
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
    /// Whether an input method is composing: the App set its text into
    /// the rows ([`InputRow::composing`]), and the caret shows steadily
    pub composing: bool,
}

/// What the input was painted as, for the pointer and the input method.
#[derive(Default)]
pub struct InputPainted {
    rows: Vec<PaintedRow>,
    /// The caret: its left, top and height
    caret: Option<(f32, f32, f32)>,
}

/// One row of the input as painted.
struct PaintedRow {
    /// Its left, top, right and bottom
    rect: [f32; 4],
    layout: Arc<RichLayout>,
    /// The character of the input it starts at
    start: usize,
    /// The bytes of it being composed
    composing: Option<Range<usize>>,
    /// The bytes of its chips: attachment tokens and `@path` mentions
    chips: Vec<Range<usize>>,
}

impl PaintedRow {
    /// How many typed characters of the row come before `byte` of its
    /// text: characters being composed aren't typed, so don't count.
    fn typed_chars(&self, byte: usize) -> usize {
        let text = &self.layout.text;
        let typed = |bytes: Range<usize>| text.get(bytes).map_or(0, |s| s.chars().count());
        match &self.composing {
            Some(range) if byte > range.start => {
                typed(0..range.start) + typed(range.end.min(byte)..byte)
            }
            _ => typed(0..byte),
        }
    }
}

impl InputPainted {
    /// The row painted under `at`.
    fn row_at(&self, at: Point) -> Option<&PaintedRow> {
        (self.rows.iter()).find(|row| {
            let [x0, y0, x1, y1] = row.rect;
            at.y >= y0 && at.y < y1 && at.x >= x0 && at.x < x1
        })
    }

    /// The character of the input a press at `at` puts the cursor before.
    pub fn char_at(&self, at: Point) -> Option<usize> {
        let row = self.row_at(at)?;
        let layout = &row.layout;
        let byte = layout.byte_at(at.x - row.rect[0], layout.height / 2.0);
        Some(row.start + row.typed_chars(byte))
    }

    /// Where a drag that selects the text is at `at`: above the first
    /// row painted, below the last, or before a character of the row at
    /// its height, off the row's ends taken as its start or end.
    pub fn drag_point(&self, at: Point) -> Option<InputDragPoint> {
        let first = self.rows.first()?;
        if at.y < first.rect[1] {
            return Some(InputDragPoint::Above);
        }
        let Some(row) = self.rows.iter().find(|row| at.y < row.rect[3]) else {
            return Some(InputDragPoint::Below);
        };
        let layout = &row.layout;
        let x = at.x.clamp(row.rect[0], row.rect[2]) - row.rect[0];
        let byte = layout.byte_at(x, layout.height / 2.0);
        Some(InputDragPoint::Char(row.start + row.typed_chars(byte)))
    }

    /// The character of the input where the chip under `at` starts, if a
    /// chip is drawn there: the App says whether it is an image's token.
    pub fn chip_at(&self, at: Point) -> Option<usize> {
        let row = self.row_at(at)?;
        let x = at.x - row.rect[0];
        let chip = (row.chips.iter()).find(|chip| {
            let (x0, x1) = (row.layout.caret(chip.start).1, row.layout.caret(chip.end).1);
            x >= x0 && x < x1
        })?;
        Some(row.start + row.typed_chars(chip.start))
    }

    /// Row `index` as painted: left, top, right and bottom.
    #[cfg(test)]
    pub fn row(&self, index: usize) -> Option<[f32; 4]> {
        self.rows.get(index).map(|row| row.rect)
    }

    /// How many rows were painted.
    #[cfg(test)]
    pub fn rows(&self) -> usize {
        self.rows.len()
    }

    /// The text row `index` was painted with, the text being composed
    /// in it.
    #[cfg(test)]
    pub fn row_text(&self, index: usize) -> Option<&str> {
        self.rows.get(index).map(|row| row.layout.text.as_str())
    }

    /// The bytes of row `index`'s text being composed, shaded.
    #[cfg(test)]
    pub fn row_composing(&self, index: usize) -> Option<Range<usize>> {
        self.rows.get(index).and_then(|row| row.composing.clone())
    }

    /// The right edge of the widest text painted, past its row's left.
    #[cfg(test)]
    pub fn widest_text(&self) -> f32 {
        (self.rows.iter())
            .map(|row| row.rect[0] + row.layout.width)
            .fold(0.0, f32::max)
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
        painted.rows.push(PaintedRow {
            rect: frame,
            layout: laid.0,
            start: row.start,
            composing: row.composing.clone(),
            chips: row.chips.clone(),
        });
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
    let caret_byte = (canvas.input.caret)
        .filter(|(at, _)| *at == index)
        .map(|(_, byte)| byte);
    let look = TypedLook::of(canvas.input.face, &Spacing::of(&pen.metrics), &pen.colors);
    let mut spans: Vec<RichSpan<'_>> = row.spans.iter().map(|span| look.span(span)).collect();
    // What an input method composes is shaded like a chip.
    let chips = row.chips.iter().chain(&row.composing);
    let placeholder = canvas.input.placeholder.as_ref();
    if let Some(placeholder) = placeholder.filter(|_| empty && index == 0) {
        spans = vec![plain(placeholder, look.regular(), pen.colors.muted)];
    }
    let layout = lay(pen, index, &spans, look.metrics);
    let origin = Point::new(left, y);
    for chip in chips {
        shade(&layout, chip.clone(), origin, pen.colors.surface, drawn);
    }
    let shaded = drawn.under.len();
    if let Some(selected) = row.selected.clone() {
        shade(&layout, selected, origin, pen.colors.accent, drawn);
    }
    let glyphs = drawn.over.len();
    pen.text.write_rich(&mut drawn.over, &layout, origin);
    if let (Some(over), Some(shades)) = (drawn.over.get_mut(glyphs..), drawn.under.get(shaded..)) {
        ink_selected(over, shades, pen.colors.selected_text);
    }
    // The App wraps the text before the box's edge; the caret, and the
    // input method's window with it, stays in the box whatever comes.
    let inside = |x: f32| x.min(right - 2.0).max(left);
    let caret = caret_byte.map(|byte| (inside(left + layout.caret(byte).1).round(), y, bottom - y));
    if let Some((x, _, _)) = caret.filter(|_| canvas.caret_on || canvas.composing) {
        let bar = zui_paint::rgba_quad([x, y + 2.0, x + 2.0, bottom - 2.0], pen.colors.fg, 0);
        drawn.over.extend(bar);
    }
    (layout, caret)
}

/// Row `index` laid out on one line in `metrics`, kept while it reads
/// the same.
fn lay(
    pen: &mut InputPen<'_>,
    index: usize,
    spans: &[RichSpan<'_>],
    metrics: RichMetrics,
) -> Arc<RichLayout> {
    let element = ElementId {
        block: INPUT_BLOCK,
        content: content_of(spans),
        bytes: spans.iter().map(|span| span.text.len()).sum(),
        element: index,
        part: 0,
    };
    let key = LayoutKey::new(element, metrics, 0);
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
    let quad = zui_paint::rgba_quad([origin.x + x0 - 2.0, y0, origin.x + x1 + 2.0, y1], color, 0);
    out.under.extend(quad.map(|quad| quad.rounded(3)));
}

/// A waiting image's thumbnail in its cells, fitted, once decoded.
fn thumbnail(pen: &mut InputPen<'_>, thumb: &PendingThumb, out: &mut Layers) {
    let [x0, y0, x1, y1] = pixels_of(thumb.cells, (pen.origin, &pen.metrics));
    let rect = Rectangle::new(Point::new(x0, y0), Size::new(x1 - x0, y1 - y0));
    let fill = zui_paint::rgba_quad([x0, y0, x1, y1], pen.colors.card, 0);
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
