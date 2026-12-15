//! What the pointer selects: a character, a word or a line, picked by
//! how many presses came in a row ([`SelectUnit::of_clicks`]), and how a
//! drag after a press grows by the same unit ([`extend`]).
//!
//! A word is a run of one class of character: word characters (letters,
//! digits and `_`, as the word moves of `line_edit` count them), blanks,
//! or other symbols, so a double click on `src/main.rs` takes `src`, `/`
//! or `main`. A line is the text between line breaks, the break left
//! out, so a single-line field is one line. Every range is grown over
//! the atoms it cuts ([`cover`]), so a chip is taken whole.
//!
//! A drag always keeps the unit it started on, and grows by whole units
//! toward the pointer, the cursor at the end that moves. Going forward
//! it takes the unit of the character before the pointer's place, going
//! back the one after it: the characters the pointer has crossed.

use crate::app::line_edit::atoms::cover;
use std::ops::Range;

/// What a press selects, and what a drag after it grows by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectUnit {
    /// One press: the cursor goes there, and a drag selects by character
    Char,
    /// Two presses in a row: the word there
    Word,
    /// Three presses in a row: the line there
    Line,
}

impl SelectUnit {
    /// The unit `clicks` presses in a row select: a fourth starts over.
    #[must_use]
    pub const fn of_clicks(clicks: u8) -> Self {
        match clicks.saturating_sub(1) % 3 {
            1 => Self::Word,
            2 => Self::Line,
            _ => Self::Char,
        }
    }
}

/// The classes of character a word is a run of one of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Word,
    Blank,
    Break,
    Other,
}

fn class(c: char) -> Class {
    if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else if c == '\n' {
        Class::Break
    } else if c.is_whitespace() {
        Class::Blank
    } else {
        Class::Other
    }
}

/// `at`, at most `text`'s end, or the char boundary before it.
fn floor_boundary(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// The unit of `text` a press at byte `at` selects, grown over `atoms`:
/// for [`SelectUnit::Char`], none, the cursor's place (inside an atom,
/// all of it).
pub(crate) fn unit_at(
    text: &str,
    at: usize,
    unit: SelectUnit,
    atoms: &[Range<usize>],
) -> Range<usize> {
    let at = floor_boundary(text, at);
    let range = match unit {
        SelectUnit::Char => at..at,
        SelectUnit::Word => word_at(text, at),
        SelectUnit::Line => line_at(text, at),
    };
    cover(range, atoms)
}

/// The word a press at `at` takes: a word on either side of it first,
/// else the run after it, else the run before it; nothing between two
/// line breaks.
fn word_at(text: &str, at: usize) -> Range<usize> {
    let after = text[at..].chars().next();
    let before = text[..at].chars().next_back();
    let start = match (before, after) {
        (_, Some(c)) if class(c) == Class::Word => at,
        (Some(c), _) if class(c) == Class::Word => at - c.len_utf8(),
        (_, Some(c)) if class(c) != Class::Break => at,
        (Some(c), _) if class(c) != Class::Break => at - c.len_utf8(),
        _ => return at..at,
    };
    word_of_char(text, start)
}

/// The run of one class holding the character starting at byte `start`;
/// a line break is a run of its own.
fn word_of_char(text: &str, start: usize) -> Range<usize> {
    let Some(first) = text[start..].chars().next() else {
        return start..start;
    };
    let kind = class(first);
    if kind == Class::Break {
        return start..start + 1;
    }
    let begin = text[..start]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| class(c) == kind)
        .last()
        .map_or(start, |(i, _)| i);
    let end = text[start..]
        .char_indices()
        .find(|&(_, c)| class(c) != kind)
        .map_or(text.len(), |(i, _)| start + i);
    begin..end
}

/// The line holding byte `at`, its break left out.
fn line_at(text: &str, at: usize) -> Range<usize> {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    start..end
}

/// A drag to byte `to` after a press that selected `anchor` by `unit`:
/// the selection's fixed end and its cursor. It holds all of `anchor`
/// and the units from it to `to`, grown over `atoms`.
pub(crate) fn extend(
    text: &str,
    anchor: &Range<usize>,
    to: usize,
    unit: SelectUnit,
    atoms: &[Range<usize>],
) -> (usize, usize) {
    let to = floor_boundary(text, to);
    if to < anchor.start {
        let reach = match unit {
            SelectUnit::Char => to,
            SelectUnit::Word => word_of_char(text, to).start,
            SelectUnit::Line => line_at(text, to).start,
        };
        let range = cover(reach.min(anchor.start)..anchor.end, atoms);
        (range.end, range.start)
    } else if to > anchor.end {
        let reach = match unit {
            SelectUnit::Char => to,
            SelectUnit::Word => {
                let crossed = text[..to].char_indices().next_back().map_or(0, |(i, _)| i);
                word_of_char(text, crossed).end
            }
            SelectUnit::Line => line_at(text, to).end,
        };
        let range = cover(anchor.start..reach.max(anchor.end), atoms);
        (range.start, range.end)
    } else {
        let range = cover(anchor.clone(), atoms);
        (range.start, range.end)
    }
}
