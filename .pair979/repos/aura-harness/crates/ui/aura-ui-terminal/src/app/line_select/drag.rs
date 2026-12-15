//! A press on a line's text held while the button is down, shared by
//! the chat input and every single-line field: what the press selected,
//! by which unit, and which way it is held past the text, if it is.
//!
//! Invariant: a drag holds the text's length at its press and counts as
//! ended once it differs, so its anchor is always bytes of the text it
//! was made on.

use super::units::{extend, unit_at, SelectUnit};
use super::{anchor_of, LineSelection};
use std::ops::Range;

/// A press on a line's text, held while the button is down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LineDrag {
    /// What the press selected: the cursor's place for one press, the
    /// word or line for more
    anchor: Range<usize>,
    unit: SelectUnit,
    /// The text's length at the press
    len: usize,
    /// Held before (`true`) or after the text shown
    pub(crate) past: Option<bool>,
}

/// A line's text, cursor and selection, borrowed to edit them.
pub(crate) struct LineParts<'a> {
    pub(crate) text: &'a mut String,
    pub(crate) cursor: &'a mut usize,
    pub(crate) selection: &'a mut Option<LineSelection>,
}

impl LineDrag {
    /// A press at byte `at` of `line`, the `clicks`-th in a row; with
    /// `extend` (Shift) one press grows from the cursor or the
    /// selection's other end. `atoms` are taken whole.
    pub(crate) fn press(
        line: &LineParts<'_>,
        at: usize,
        (clicks, extend): (u8, bool),
        atoms: &[Range<usize>],
    ) -> Self {
        let text = line.text.as_str();
        let unit = SelectUnit::of_clicks(clicks);
        let anchor = if extend && unit == SelectUnit::Char {
            let at = anchor_of(text, *line.cursor, line.selection.as_ref());
            at..at
        } else {
            unit_at(text, at, unit, atoms)
        };
        Self {
            anchor,
            unit,
            len: text.len(),
            past: None,
        }
    }

    /// Whether the drag still holds for `text`: it has the length it had
    /// at the press.
    pub(crate) fn holds(&self, text: &str) -> bool {
        self.len == text.len()
            && text.is_char_boundary(self.anchor.start)
            && text.is_char_boundary(self.anchor.end)
    }

    /// Select from the anchor to byte `to` of `line` by the press's unit,
    /// the cursor at the end that moves. Returns whether the drag still
    /// holds; one whose text changed selects nothing.
    pub(crate) fn extend_to(
        &self,
        line: &mut LineParts<'_>,
        to: usize,
        atoms: &[Range<usize>],
    ) -> bool {
        let text = line.text.as_str();
        if !self.holds(text) {
            return false;
        }
        let (fixed, cursor) = extend(text, &self.anchor, to, self.unit, atoms);
        *line.selection = (fixed != cursor).then(|| LineSelection::new(fixed, cursor, text));
        *line.cursor = cursor;
        true
    }
}
