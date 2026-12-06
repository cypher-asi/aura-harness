//! The regions of a drawn frame a front end paints its own way, taken out
//! of the cells as runs: words in the content face, one-column icon
//! glyphs centred across the icon column, and held shimmers.
//!
//! The widgets tag such cells with an underline color no drawn underline
//! uses. [`collect`] records each tagged run and clears the tag, so a
//! terminal presents ordinary cells and just ignores the runs.

use crate::animation::SHIMMER_MARK;
use crate::components::{CONTENT_MARK, ICON_MARK, TERMINAL_MARK};
use ratatui::buffer::Buffer;
use ratatui::style::Color;

/// What a [`CellRun`] holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RunKind {
    /// A panel item's words, set in the content face. The columns stay
    /// where the grid put them; the desktop draws the glyphs in the
    /// proportional face, left-aligned, without reflowing the line.
    Content,
    /// A row's one-column icon glyph (an agent's dot, the spinner, a `#`
    /// or `@` mark), which a front end that draws icons itself centres
    /// across the two-cell icon column, so it lines up with a two-cell
    /// icon such as the fold chevron.
    CentredIcon,
    /// A held shimmer: text the front end retouches with a band of
    /// light, `hi` the band's highlight.
    Shimmer {
        /// The band's highlight
        hi: Color,
    },
}

/// One run of cells on a screen row that a front end paints its own way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CellRun {
    /// Screen row
    pub y: u16,
    /// First column of the run
    pub x: u16,
    /// Columns the run covers from `x`
    pub width: u16,
    /// What the run holds
    pub kind: RunKind,
}

impl CellRun {
    /// Whether the run covers the cell at `x`, `y`.
    #[must_use]
    pub fn contains(&self, x: u16, y: u16) -> bool {
        self.y == y && self.x <= x && x < self.x.saturating_add(self.width)
    }
}

/// The runs in `buffer`, row after row, left to right. Each tagged cell
/// is cleared back to an ordinary underline color, and a held shimmer's
/// cells, whose background is the band's highlight, to no background.
/// Terminal-face marks are cleared too: the terminal-face columns of
/// prose reach a front end another way, so a hovered link's underline
/// takes the cell's own color.
///
/// Blanks at the start of a content run are left out: a proportional
/// space is narrower than a cell, so words after them would start left
/// of their column. Blanks at its end stay, as room for words that set
/// wider than their cells, such as capitals.
pub fn collect(buffer: &mut Buffer) -> Vec<CellRun> {
    let mut runs = Vec::new();
    let (width, height) = (buffer.area.width, buffer.area.height);
    for y in 0..height {
        let mut x = 0;
        while x < width {
            let Some(kind) = kind_at(buffer, x, y) else {
                x += 1;
                continue;
            };
            let start = x;
            while x < width && kind_at(buffer, x, y) == Some(kind) {
                clear(&mut buffer[(x, y)], kind);
                x += 1;
            }
            if let Some(run) = run_of(buffer, kind, (start, x), y) {
                runs.push(run);
            }
        }
    }
    clear_terminal_marks(buffer);
    runs
}

/// What the cell at `x`, `y` is tagged as, if anything.
fn kind_at(buffer: &Buffer, x: u16, y: u16) -> Option<RunKind> {
    let cell = &buffer[(x, y)];
    match cell.underline_color {
        CONTENT_MARK => Some(RunKind::Content),
        ICON_MARK => Some(RunKind::CentredIcon),
        SHIMMER_MARK => Some(RunKind::Shimmer { hi: cell.bg }),
        _ => None,
    }
}

/// Clear the tag of a cell in a run of `kind`.
fn clear(cell: &mut ratatui::buffer::Cell, kind: RunKind) {
    cell.underline_color = Color::Reset;
    if let RunKind::Shimmer { .. } = kind {
        cell.bg = Color::Reset;
    }
}

/// The run of `kind` over the columns `start..end` of row `y`, a content
/// run from its first non-blank cell and none when it is all blank.
fn run_of(buffer: &Buffer, kind: RunKind, (start, end): (u16, u16), y: u16) -> Option<CellRun> {
    let first = match kind {
        RunKind::Content => {
            let blank = |at: u16| buffer[(at, y)].symbol().trim().is_empty();
            (start..end).find(|&at| !blank(at))?
        }
        RunKind::CentredIcon | RunKind::Shimmer { .. } => start,
    };
    Some(CellRun {
        y,
        x: first,
        width: end - first,
        kind,
    })
}

/// Clear every cell's [`TERMINAL_MARK`] back to an ordinary underline
/// color. Nothing reads the mark from the buffer (the terminal-face
/// columns of prose reach a front end on their own), so a terminal never
/// receives it.
fn clear_terminal_marks(buffer: &mut Buffer) {
    for cell in &mut buffer.content {
        if cell.underline_color == TERMINAL_MARK {
            cell.underline_color = Color::Reset;
        }
    }
}

#[cfg(test)]
mod tests;
