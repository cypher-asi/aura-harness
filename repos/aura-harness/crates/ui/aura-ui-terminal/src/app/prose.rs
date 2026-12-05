//! The chat's prose as drawn in the last frame, so a front end that is not
//! bound to a cell grid can set it in a proportional font.

use super::App;
use crate::components::{CONTENT_MARK, ICON_MARK, TERMINAL_MARK};
use crate::renderer::ChatLineCache;
use ratatui::buffer::{Buffer, Cell};
use ratatui::style::{Color, Modifier};
use std::ops::Range;

/// How wide text in a proportional face is, in cells, given its bold and
/// italic modifiers. Chat prose wraps to it when a front end sets one.
pub type ProseMeasure = fn(&str, Modifier) -> f32;

/// One run of a panel item's words, set in the content face. The columns
/// stay where the grid put them; the desktop draws the glyphs in the
/// proportional face, left-aligned, without reflowing the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentRun {
    /// Screen row
    pub y: u16,
    /// First column of the words
    pub x: u16,
    /// Columns the words cover from `x`
    pub width: u16,
}

/// One screen row of the user's or the agent's flowing text: not code, a
/// table, tool output or chrome, whose columns have to line up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProseRow {
    /// Screen row
    pub y: u16,
    /// First column of the text
    pub x: u16,
    /// Columns the text covers from `x`
    pub width: u16,
    /// Columns from `x` that hold a list marker, quote bar or indent,
    /// which stay on the cell grid so wrapped lines line up
    pub indent: u16,
    /// Columns of inline code, which stay monospace
    pub code: Vec<Range<u16>>,
    /// What the row's cells held when the chat was drawn
    symbols: String,
}

impl ProseRow {
    pub(crate) fn new(
        buffer: &Buffer,
        (x, y): (u16, u16),
        (width, indent): (u16, u16),
        code: Vec<Range<u16>>,
    ) -> Self {
        Self {
            y,
            x,
            width,
            indent,
            code,
            symbols: symbols(buffer, x, y, width),
        }
    }

    /// Whether nothing drawn after the chat changed the row's text.
    fn uncovered(&self, buffer: &Buffer) -> bool {
        symbols(buffer, self.x, self.y, self.width) == self.symbols
    }
}

/// The content-face runs in `buffer`. Each marked cell is cleared back
/// to an ordinary underline color. Blanks at the start of a run are left
/// out: a proportional space is narrower than a cell, so words after them
/// would start left of their column. Blanks at its end stay, as room for
/// words that set wider than their cells, such as capitals.
pub(crate) fn content_runs_in(buffer: &mut Buffer) -> Vec<ContentRun> {
    let mut runs = Vec::new();
    let (width, height) = (buffer.area.width, buffer.area.height);
    for y in 0..height {
        let mut x = 0;
        while x < width {
            if buffer[(x, y)].underline_color != CONTENT_MARK {
                x += 1;
                continue;
            }
            let start = x;
            while x < width && buffer[(x, y)].underline_color == CONTENT_MARK {
                buffer[(x, y)].underline_color = Color::Reset;
                x += 1;
            }
            let blank = |at: u16| buffer[(at, y)].symbol().trim().is_empty();
            let Some(first) = (start..x).find(|&at| !blank(at)) else {
                continue;
            };
            runs.push(ContentRun {
                y,
                x: first,
                width: x - first,
            });
        }
    }
    runs
}

/// Clear every cell's [`ICON_MARK`] back to an ordinary underline color,
/// for a terminal, which draws a glyph in its own cell.
pub(crate) fn clear_icon_marks(buffer: &mut Buffer) {
    for cell in &mut buffer.content {
        if cell.underline_color == ICON_MARK {
            cell.underline_color = Color::Reset;
        }
    }
}

/// Clear every cell's [`TERMINAL_MARK`] back to an ordinary underline
/// color. Nothing reads the mark from the buffer (the terminal-face
/// columns of prose reach a front end through [`ProseRow::code`]), so a
/// terminal never receives it and a hovered link's underline takes the
/// cell's own color.
pub(crate) fn clear_terminal_marks(buffer: &mut Buffer) {
    for cell in &mut buffer.content {
        if cell.underline_color == TERMINAL_MARK {
            cell.underline_color = Color::Reset;
        }
    }
}

fn symbols(buffer: &Buffer, x: u16, y: u16, width: u16) -> String {
    (x..x.saturating_add(width))
        .filter_map(|x| buffer.cell((x, y)))
        .map(Cell::symbol)
        .collect()
}

impl App {
    /// Wrap the chat's prose to text set in a proportional face, `measure`
    /// wide. Each prose row then packs its text into the cells it would
    /// cover, for [`Self::prose_rows`] to set in that face.
    pub fn set_prose_measure(&mut self, measure: ProseMeasure) {
        self.chat.prose_measure = Some(measure);
        self.chat.chat_lines = ChatLineCache::default();
        // An open plan was laid out with the old widths too.
        if let Some(super::DetailView::Plan(doc)) = self.detail.view.as_mut() {
            doc.layout.key = None;
        }
    }

    pub(crate) const fn prose_measure(&self) -> Option<ProseMeasure> {
        self.chat.prose_measure
    }

    /// Panel item lines from the last frame, in the content face.
    #[must_use]
    pub fn content_runs(&self) -> &[ContentRun] {
        &self.chat.content_runs
    }

    /// Record the content-face runs in `buffer` and clear their mark and
    /// the terminal-face one, so a terminal presents ordinary cells.
    pub(crate) fn collect_content_runs(&mut self, buffer: &mut Buffer) {
        self.chat.content_runs = content_runs_in(buffer);
        clear_terminal_marks(buffer);
        if !self.front_end_draws_icons() {
            clear_icon_marks(buffer);
        }
    }

    /// The chat's prose rows in the last frame, top to bottom.
    #[must_use]
    pub fn prose_rows(&self) -> &[ProseRow] {
        &self.chat.prose_rows
    }

    pub(crate) fn set_prose_rows(&mut self, rows: Vec<ProseRow>) {
        self.chat.prose_rows = rows;
    }

    /// Forget the prose rows an overlay or menu was drawn over.
    pub(crate) fn drop_covered_prose(&mut self, buffer: &Buffer) {
        self.chat.prose_rows.retain(|row| row.uncovered(buffer));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::terminal_text;
    use crate::Theme;
    use ratatui::layout::Rect;
    use ratatui::style::Style;

    #[test]
    fn terminal_marks_are_cleared_and_other_marks_kept() {
        let theme = Theme::default();
        let mut buffer = Buffer::empty(Rect::new(0, 0, 3, 1));
        buffer[(0, 0)].set_style(terminal_text(&theme, Style::default()));
        buffer[(1, 0)].set_style(Style::default().underline_color(ICON_MARK));
        clear_terminal_marks(&mut buffer);
        assert_eq!(buffer[(0, 0)].underline_color, Color::Reset);
        assert_eq!(buffer[(0, 0)].fg, theme.colors.secondary, "keeps its gray");
        assert_eq!(buffer[(1, 0)].underline_color, ICON_MARK);
    }
}
