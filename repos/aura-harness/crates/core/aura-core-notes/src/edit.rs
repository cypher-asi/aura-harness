//! Text changes shared by the editing commands, the sidekick's edits and
//! the merge: a [`TextEdit`] replaces a byte range, a [`TextChange`] is
//! the edits of one step and the selection after it.

use serde::{Deserialize, Serialize};
use std::ops::Range;

/// Replace `range` (bytes of the text before the change) with `insert`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextEdit {
    /// What it replaces
    pub range: Range<usize>,
    /// What it puts there
    pub insert: String,
}

impl TextEdit {
    /// Put `insert` at `at`.
    #[must_use]
    pub fn insert(at: usize, insert: impl Into<String>) -> Self {
        Self {
            range: at..at,
            insert: insert.into(),
        }
    }

    /// Replace `range` with `insert`.
    #[must_use]
    pub fn replace(range: Range<usize>, insert: impl Into<String>) -> Self {
        Self {
            range,
            insert: insert.into(),
        }
    }

    /// Remove `range`.
    #[must_use]
    pub const fn delete(range: Range<usize>) -> Self {
        Self {
            range,
            insert: String::new(),
        }
    }
}

/// The caret and the other end of the selection, as byte offsets; equal
/// when nothing is selected.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    /// Where the selection started
    pub anchor: usize,
    /// Where the caret is
    pub head: usize,
}

impl Selection {
    /// A caret at `at`, selecting nothing.
    #[must_use]
    pub const fn caret(at: usize) -> Self {
        Self {
            anchor: at,
            head: at,
        }
    }

    /// `anchor` to `head`.
    #[must_use]
    pub const fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head }
    }

    /// The selected bytes, low end first.
    #[must_use]
    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    /// Whether nothing is selected.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.anchor == self.head
    }
}

/// One step: its edits, sorted and apart, and the selection after.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextChange {
    /// The edits, in the text before the change
    pub edits: Vec<TextEdit>,
    /// The selection in the text after
    pub selection: Selection,
}

/// Why edits can't apply.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditRangeError {
    /// A range ends past the text or isn't on `char` boundaries.
    #[error("edit range {start}..{end} is not inside the text on char boundaries")]
    OutOfBounds {
        /// Its start
        start: usize,
        /// Its end
        end: usize,
    },
    /// Two edits overlap, or aren't sorted.
    #[error("edits overlap or are out of order at {0}")]
    Overlap(usize),
}

/// `text` with `edits` applied.
///
/// # Errors
/// [`EditRangeError`] when a range is out of bounds or edits overlap.
pub fn apply_edits(text: &str, edits: &[TextEdit]) -> Result<String, EditRangeError> {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for edit in edits {
        let Range { start, end } = edit.range.clone();
        if start > end || end > text.len() || !text.is_char_boundary(start) {
            return Err(EditRangeError::OutOfBounds { start, end });
        }
        if !text.is_char_boundary(end) {
            return Err(EditRangeError::OutOfBounds { start, end });
        }
        if start < at {
            return Err(EditRangeError::Overlap(start));
        }
        out.push_str(&text[at..start]);
        out.push_str(&edit.insert);
        at = end;
    }
    out.push_str(&text[at..]);
    Ok(out)
}

/// Where byte `offset` of the text before `edits` lands after them. An
/// offset inside a replaced range moves to the end of what replaced it.
#[must_use]
pub fn map_offset(offset: usize, edits: &[TextEdit]) -> usize {
    let mut shift: isize = 0;
    for edit in edits {
        if edit.range.start > offset {
            break;
        }
        let removed = edit.range.len().cast_signed();
        let added = edit.insert.len().cast_signed();
        if offset < edit.range.end {
            return (edit.range.start.cast_signed() + shift + added).cast_unsigned();
        }
        shift += added - removed;
    }
    (offset.cast_signed() + shift).cast_unsigned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_apply_in_order() {
        let edits = [
            TextEdit::insert(0, "# "),
            TextEdit::replace(4..9, "there"),
            TextEdit::delete(9..10),
        ];
        assert_eq!(
            apply_edits("hey world!", &edits).unwrap(),
            "# hey there"
        );
    }

    #[test]
    fn bad_edits_are_refused() {
        assert!(apply_edits("ab", &[TextEdit::delete(1..3)]).is_err());
        assert!(apply_edits("é", &[TextEdit::delete(0..1)]).is_err());
        let overlapping = [TextEdit::delete(0..2), TextEdit::delete(1..3)];
        assert_eq!(
            apply_edits("abc", &overlapping),
            Err(EditRangeError::Overlap(1))
        );
    }

    #[test]
    fn offsets_follow_edits() {
        let edits = [TextEdit::insert(2, "xx"), TextEdit::replace(5..8, "y")];
        for (before, after) in [(0, 0), (2, 4), (4, 6), (6, 8), (8, 8), (10, 10)] {
            assert_eq!(map_offset(before, &edits), after, "{before}");
        }
    }

    #[test]
    fn selections_order_their_ends() {
        assert_eq!(Selection::new(5, 2).range(), 2..5);
        assert!(Selection::caret(3).is_empty());
    }
}
