//! Visual rows: each line soft-wrapped at `columns`, hidden bytes taking
//! no columns and a widget taking its text's, and the columns of an
//! offset in its row and back.

use super::buffer::Buffer;
use super::{Hidden, TextAreaProps};
use std::ops::Range;

/// One row as drawn: part of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisualRow {
    /// The line it is part of, from 0
    pub line: usize,
    /// Its bytes; the last row of a line ends at the line's end
    pub range: Range<usize>,
    /// Whether it starts its line
    pub first_in_line: bool,
}

/// What sits at a byte of a row, as the row is walked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Piece<'a> {
    /// A char, `width` columns
    Char { at: usize, c: char, width: usize },
    /// A hidden range starting here, shown as `widget` (or nothing)
    Hidden { hidden: &'a Hidden, width: usize },
}

impl Piece<'_> {
    pub(super) fn start(&self) -> usize {
        match self {
            Self::Char { at, .. } => *at,
            Self::Hidden { hidden, .. } => hidden.range.start,
        }
    }

    pub(super) fn end(&self) -> usize {
        match self {
            Self::Char { at, c, .. } => at + c.len_utf8(),
            Self::Hidden { hidden, .. } => hidden.range.end,
        }
    }

    pub(super) const fn width(&self) -> usize {
        match self {
            Self::Char { width, .. } | Self::Hidden { width, .. } => *width,
        }
    }
}

/// The pieces of `range` of the text, hidden ranges whole.
pub(super) fn pieces<'a>(
    buffer: &'a Buffer,
    props: &'a TextAreaProps,
    range: Range<usize>,
) -> impl Iterator<Item = Piece<'a>> + 'a {
    let hidden = &props.decorations.hidden;
    let mut next_hidden = hidden.partition_point(|h| h.range.end <= range.start);
    let mut at = range.start;
    std::iter::from_fn(move || {
        if at >= range.end {
            return None;
        }
        if let Some(h) = hidden.get(next_hidden).filter(|h| h.range.start <= at) {
            next_hidden += 1;
            at = h.range.end.max(at + 1).min(buffer.len());
            let width = h.widget.as_ref().map_or(0, |w| text_width(&w.text, props));
            return Some(Piece::Hidden { hidden: h, width });
        }
        let c = buffer.text()[at..].chars().next()?;
        let piece = Piece::Char {
            at,
            c,
            width: (props.char_width)(c),
        };
        at += c.len_utf8();
        Some(piece)
    })
}

fn text_width(text: &str, props: &TextAreaProps) -> usize {
    text.chars().map(props.char_width).sum()
}

/// Every visual row of the text.
pub(super) fn rows(buffer: &Buffer, props: &TextAreaProps) -> Vec<VisualRow> {
    let mut rows = Vec::with_capacity(buffer.lines());
    for line in 0..buffer.lines() {
        wrap_line(buffer, props, line, &mut rows);
    }
    rows
}

/// Line `line`'s rows, wrapped where the next piece would pass
/// `columns`.
fn wrap_line(buffer: &Buffer, props: &TextAreaProps, line: usize, rows: &mut Vec<VisualRow>) {
    let range = buffer.line_range(line);
    let mut start = range.start;
    let mut used = 0;
    if props.columns > 0 {
        for piece in pieces(buffer, props, range.clone()) {
            if used > 0 && used + piece.width() > props.columns {
                rows.push(row(line, start..piece.start(), start == range.start));
                start = piece.start();
                used = 0;
            }
            used += piece.width();
        }
    }
    rows.push(row(line, start..range.end, start == range.start));
}

const fn row(line: usize, range: Range<usize>, first_in_line: bool) -> VisualRow {
    VisualRow {
        line,
        range,
        first_in_line,
    }
}

/// The visual row holding byte `at` (the later one where two meet).
pub(super) fn row_of(rows: &[VisualRow], at: usize) -> usize {
    let after = rows.partition_point(|row| row.range.start <= at);
    let index = after.saturating_sub(1);
    // At a wrapped row's end the caret sits at the next row's start.
    index
}

/// The column `at` sits at in `row`.
pub(super) fn column_of(
    buffer: &Buffer,
    props: &TextAreaProps,
    row: &VisualRow,
    at: usize,
) -> usize {
    pieces(buffer, props, row.range.clone())
        .take_while(|piece| piece.end() <= at)
        .map(|piece| piece.width())
        .sum()
}

/// The byte of `row` nearest `column`, never inside a hidden range.
pub(super) fn offset_in(
    buffer: &Buffer,
    props: &TextAreaProps,
    row: &VisualRow,
    column: usize,
) -> usize {
    let mut used = 0;
    for piece in pieces(buffer, props, row.range.clone()) {
        let width = piece.width();
        if column < used + width {
            let past_middle = (column - used) * 2 >= width;
            return if past_middle {
                piece.end()
            } else {
                piece.start()
            };
        }
        used += width;
    }
    row.range.end
}

/// The widget drawn at `column` of `row`, if one is.
pub(super) fn widget_at<'a>(
    buffer: &'a Buffer,
    props: &'a TextAreaProps,
    row: &VisualRow,
    column: usize,
) -> Option<u32> {
    let mut used = 0;
    for piece in pieces(buffer, props, row.range.clone()) {
        let width = piece.width();
        if let Piece::Hidden { hidden, .. } = piece {
            if (used..used + width).contains(&column) {
                return hidden.widget.as_ref().map(|w| w.id);
            }
        }
        used += width;
    }
    None
}
