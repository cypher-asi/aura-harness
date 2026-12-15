//! Code blocks in the native chat: a code block in a rounded box with
//! its language and a copy button, each line highlighted as the terminal
//! highlights it.
//!
//! Lines keep their columns and never wrap: a line longer than the box
//! scrolls sideways inside it ([`scroll`]), its glyphs cut to the box's
//! text window, and a thumb under the code shows where the window is.
//! The copy button copies the block's code exactly as written
//! (`CodeView::copy`: no language, no line numbers, its own whitespace);
//! selecting the text in the box and copying works as it does anywhere
//! in the chat.

use super::block::Cursor;
use super::hits::{Spot, SpotKind};
use super::look::{plain, rich_spans};
use crate::geom::{Point, Rectangle, Size};
use crate::scene::Quad;
use crate::text::{Face, Family, RichLayout};
use crate::zui_paint;
use aura_ui::icon::Icon;
use aura_ui_terminal::view::chat::CodeView;
use scroll::{thumb_pill, CodeWindow, THUMB_RADIUS};
use std::sync::Arc;

mod marks;
pub mod scroll;
#[cfg(test)]
mod tests;

pub(super) use marks::{mark_copied, Copied};
pub use marks::{CodeControl, CodeHover};
pub use scroll::CodeScrolls;

/// Cells from a code box's sides to its text and its copy button.
const CODE_INSET: f32 = 2.0;

impl Cursor<'_, '_> {
    /// A fenced code block. Its text starts [`CODE_INSET`] cells into the
    /// box, where the grid's sat: past the box's border and a blank. A
    /// row above the code holds its language and copy button. One empty
    /// row separates the header and the last code row from the box edges;
    /// the thumb of a block that scrolls sits in the one under the code.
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
        let header_top = top + space.line;
        self.y = header_top;
        if !code.language.is_empty() {
            let label = [plain(&code.language, Face::mono(false), colors.muted)];
            let layout = self.lay(0, &label, space.mono());
            self.write(&layout, pad, None);
        }
        self.copy_button(Point::new(left + width - pad - space.cell_h, header_top));
        self.y = header_top + space.line;
        let window = self.code_lines(code, (left, left + width), pad);
        let bottom = self.y + space.line;
        self.code_area([left, top, left + width, bottom], &window);
        let shade = zui_paint::rgba_quad([left, top, left + width, bottom], colors.surface, 0);
        if let Some(shade) = shade {
            self.out.under.insert(start, shade.rounded(6));
        }
        self.y = bottom + space.line / 2.0;
    }

    /// The code's lines, one a row from the cursor down, in the window of
    /// a box from `edges.0` to `edges.1` whose text is inset `inset`
    /// pixels, scrolled as far as the user left it. Returns the window.
    fn code_lines(&mut self, code: &CodeView, edges: (f32, f32), inset: f32) -> CodeWindow {
        let space = self.pen.space;
        let colors = self.pen.colors;
        let layouts: Vec<Option<Arc<RichLayout>>> = (code.lines.iter().enumerate())
            .map(|(row, line)| {
                let mut spans = rich_spans(line, colors.text);
                for span in &mut spans {
                    span.face.family = Family::Mono;
                    span.boxed = false;
                }
                (!spans.is_empty()).then(|| self.lay(row + 1, &spans, space.mono()))
            })
            .collect();
        let widest =
            (layouts.iter().flatten()).fold(0.0_f32, |widest, layout| widest.max(layout.width));
        let scrolled = self.pen.scrolls.get(self.block.id, self.index);
        let window = CodeWindow::new(edges, (inset, space.cell_w), widest, scrolled);
        for (row, layout) in layouts.iter().enumerate() {
            if let Some(layout) = layout {
                self.code_line(layout, &window, row + 1);
            }
            self.y += space.cell_h;
        }
        window
    }

    /// Write `layout`, text `part` of the block, on the next row from the
    /// window's origin, its glyphs cut to the window; a selection reaches
    /// it inside the window only.
    fn code_line(&mut self, layout: &Arc<RichLayout>, window: &CodeWindow, part: usize) {
        let at = Point::new(window.origin(), self.y);
        let from = self.out.over.len();
        self.pen.text.write_rich(&mut self.out.over, layout, at);
        cut_columns(&mut self.out.over, from, window.clip);
        let (left, right) = window.clip;
        self.spots.push(Spot {
            rect: [left, at.y, right, at.y + layout.height],
            kind: SpotKind::Text {
                element: self.index,
                part,
                layout: Arc::clone(layout),
                scroll: Some(left - at.x),
            },
        });
    }

    /// The box `rect` of a code block in `window`: when its lines are too
    /// long for it, a spot the wheel scrolls it by and the scroll bar's
    /// thumb in the row under the code, in the line gray at rest
    /// (`color.line`; [`marks`] lights it in the accent).
    fn code_area(&mut self, rect: [f32; 4], window: &CodeWindow) {
        let Some((x0, x1)) = window.thumb() else {
            return;
        };
        self.spots.push(Spot {
            rect,
            kind: SpotKind::CodeArea {
                element: self.index,
                overflow: window.overflow,
                travel: window.travel(),
            },
        });
        let row = [x0, rect[3] - self.pen.space.line, x1, rect[3]];
        self.spots.push(Spot {
            rect: row,
            kind: SpotKind::CodeThumb {
                element: self.index,
            },
        });
        let thumb = zui_paint::rgba_quad(thumb_pill(row), self.pen.colors.faint, THUMB_RADIUS);
        self.out.under.extend(thumb);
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
        zui_paint::icon(
            (&mut *self.pen.text, &mut self.out.over),
            Icon::Copy,
            (rect, size),
            self.pen.colors.muted,
        );
    }

    /// The copy buttons the terminal drew in the block's rows
    /// (`ChatBlock::copies`), each a spot over its cells that takes a
    /// click before the row's fold does.
    pub(super) fn row_copy_spots(&mut self) {
        let (left, cell_w, cell_h) = (self.pen.left, self.pen.space.cell_w, self.pen.space.cell_h);
        for (index, copy) in self.block.copies.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = self.y + cell_h * copy.row as f32;
            let x = left + cell_w * f32::from(copy.column);
            self.spots.push(Spot {
                rect: [x, y, x + cell_w * f32::from(copy.width), y + cell_h],
                kind: SpotKind::RowCopy { index },
            });
        }
    }
}

/// Cut the quads of `quads` from `from` on to the columns between
/// `left` and `right`, dropping those wholly outside.
#[allow(clippy::cast_possible_truncation)]
fn cut_columns(quads: &mut Vec<Quad>, from: usize, (left, right): (f32, f32)) {
    let edges = [
        left.round() as i32,
        i32::MIN,
        right.round() as i32,
        i32::MAX,
    ];
    let cut: Vec<Quad> = (quads.drain(from..))
        .filter_map(|quad| crate::canvas::clipped(&quad, edges))
        .collect();
    quads.extend(cut);
}
