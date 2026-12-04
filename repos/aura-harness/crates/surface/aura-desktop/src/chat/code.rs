//! Code blocks and tables in the native chat: a code block in a rounded
//! box with its language and a copy button, each line highlighted as the
//! terminal highlights it; a table set out in monospace columns.

use super::block::{Cursor, Pen};
use super::hits::{Spot, SpotKind};
use super::kept::Kept;
use super::look::{plain, rich_spans};
use crate::geom::{Point, Rectangle, Size};
use crate::scene::{Layers, Quad};
use crate::text::{Face, Family};
use aura_ui::icon::Icon;
use aura_ui_terminal::components::COPIED_MARK;
use aura_ui_terminal::view::chat::{CodeView, ColumnAlign, TableView};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color as TermColor, Style};
use rustc_hash::FxHashMap;
use unicode_width::UnicodeWidthStr;

/// Cells from a code box's sides to its text and its copy button.
const CODE_INSET: f32 = 2.0;

impl Cursor<'_, '_> {
    /// A fenced code block. Its text starts [`CODE_INSET`] cells into the
    /// box, where the grid's sat: past the box's border and a blank.
    pub(super) fn code(&mut self, code: &CodeView) {
        let (space, colors) = (self.pen.space, self.pen.colors);
        let pad = space.cell_w * CODE_INSET;
        // The box goes under this element's quads only: in front of the
        // block's, it would move the quads of the elements before it off
        // their recorded starts.
        let start = self.out.under.len();
        self.y += space.line / 2.0;
        let top = self.y;
        let (left, width) = (self.pen.left, self.pen.width);
        if !code.language.is_empty() {
            let label = [plain(&code.language, Face::mono(false), colors.muted)];
            let layout = self.lay(0, &label, space.mono());
            self.write(&layout, pad, None);
        }
        self.copy_button(Point::new(left + width - pad - space.cell_h, top));
        self.y = top + space.line;
        for (row, line) in code.lines.iter().enumerate() {
            let mut spans = rich_spans(line, colors.text);
            for span in &mut spans {
                span.face.family = Family::Mono;
            }
            if !spans.is_empty() {
                let layout = self.lay(row + 1, &spans, space.mono());
                self.write(&layout, pad, Some(row + 1));
            }
            self.y += space.cell_h;
        }
        let bottom = self.y + space.cell_w / 2.0;
        let shade = Quad::solid(left, top, left + width, bottom, colors.surface);
        if let Some(shade) = shade {
            self.out.under.insert(start, shade.rounded(6));
        }
        self.y = bottom + space.line / 2.0;
    }

    /// The copy button, its top left at `at`.
    fn copy_button(&mut self, at: Point) {
        let side = self.pen.space.cell_h;
        let rect = Rectangle::new(at, Size::new(side, side));
        self.spots.push(Spot {
            rect: [at.x, at.y, at.x + side, at.y + side],
            kind: SpotKind::Copy {
                element: self.index,
            },
        });
        let size = crate::shapes::icon::cell_size(Rectangle::new(
            at,
            Size::new(self.pen.space.cell_w, side),
        ));
        crate::shapes::icon::icon_in(
            &mut self.out.over,
            self.pen.text.atlas_mut(),
            Icon::Copy,
            rect,
            size,
            self.pen.colors.muted,
        );
    }

    /// A table, its header row first.
    pub(super) fn table(&mut self, table: &TableView) {
        let colors = self.pen.colors;
        let face = Face::mono(false);
        for (row, text) in table_rows(table).iter().enumerate() {
            let color = if row == 0 { colors.text } else { colors.muted };
            let spans = [plain(text, face, color)];
            let layout = self.lay(row, &spans, self.pen.space.mono());
            self.y += self.write(&layout, 0.0, Some(row));
        }
    }
}

/// Mark the copy button of the code block that just copied, when it is
/// on screen: see [`copied_spot`] and [`paint_copied`].
pub(super) fn mark_copied(
    copied: Option<(u64, usize)>,
    (blocks, placed): (&FxHashMap<u64, Kept>, &[(u64, f32)]),
    pen: &mut Pen<'_>,
    out: &mut Layers,
) {
    if let Some(rect) = copied_spot(copied, blocks, placed) {
        paint_copied(pen, rect, out);
    }
}

/// Where the copy button of the code block that just copied (`copied`:
/// its block and element) is on screen, as kept in `blocks` and placed
/// at `placed`: left, top, right and bottom in the window.
pub(super) fn copied_spot(
    copied: Option<(u64, usize)>,
    blocks: &FxHashMap<u64, Kept>,
    placed: &[(u64, f32)],
) -> Option<[f32; 4]> {
    let (block, element) = copied?;
    let top = placed.iter().find(|(id, _)| *id == block)?.1;
    let spot = (blocks.get(&block)?.painted.spots.iter())
        .find(|spot| matches!(spot.kind, SpotKind::Copy { element: at } if at == element))?;
    let [x0, y0, x1, y1] = spot.rect;
    Some([x0, top + y0, x1, top + y1])
}

/// Over the copy button that just copied, at `rect`: the code box's
/// shade over its icon, then `✓` in the accent, as the grid's
/// `CopyButton` shows it copied, until `design::COPIED_FLASH` passes.
pub(super) fn paint_copied(pen: &mut Pen<'_>, rect: [f32; 4], out: &mut Layers) {
    let [x0, y0, x1, y1] = rect;
    out.over
        .extend(Quad::solid(x0, y0, x1, y1, pen.colors.surface));
    let [r, g, b, _] = pen.colors.accent;
    let mut buffer = Buffer::empty(Rect::new(0, 0, 1, 1));
    buffer.set_string(
        0,
        0,
        COPIED_MARK,
        Style::default().fg(TermColor::Rgb(r, g, b)),
    );
    let mut mark = Layers::default();
    let left = x0 + ((x1 - x0) - pen.space.cell_w) / 2.0;
    let style = (pen.metrics, pen.palette);
    crate::paint::paint_cells(pen.text, style, left, &buffer.content, &mut mark);
    #[allow(clippy::cast_possible_truncation)]
    out.extend_lowered(&mark, y0.round() as i32);
}

/// The rows of `table` as monospace lines: the header, a rule, the body
/// rows, each column as wide as its widest cell.
pub(super) fn table_rows(table: &TableView) -> Vec<String> {
    let text = |cell: &[aura_ui_terminal::view::chat::Span]| -> String {
        cell.iter().map(|span| span.text.as_str()).collect()
    };
    let header: Vec<String> = table.header.iter().map(|cell| text(cell)).collect();
    let body: Vec<Vec<String>> = table
        .rows
        .iter()
        .map(|row| row.iter().map(|cell| text(cell)).collect())
        .collect();
    let widths: Vec<usize> = (0..header.len())
        .map(|col| {
            std::iter::once(&header)
                .chain(&body)
                .filter_map(|row| row.get(col))
                .map(|cell| cell.width())
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |row: &[String]| -> String {
        let cells: Vec<String> = widths
            .iter()
            .enumerate()
            .map(|(col, width)| {
                let cell = row.get(col).map_or("", String::as_str);
                let room = width.saturating_sub(cell.width());
                match table.alignments.get(col) {
                    Some(ColumnAlign::Right) => format!("{}{cell}", " ".repeat(room)),
                    Some(ColumnAlign::Center) => {
                        let left = room / 2;
                        format!("{}{cell}{}", " ".repeat(left), " ".repeat(room - left))
                    }
                    _ => format!("{cell}{}", " ".repeat(room)),
                }
            })
            .collect();
        cells.join(" \u{2502} ")
    };
    let rule: Vec<String> = widths
        .iter()
        .map(|width| "\u{2500}".repeat(*width))
        .collect();
    let mut rows = vec![line(&header), rule.join("\u{2500}\u{253c}\u{2500}")];
    rows.extend(body.iter().map(|row| line(row)));
    rows
}
