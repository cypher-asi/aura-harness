//! A selection in a line being edited: Ctrl+A (or Super+A) selects the
//! whole line, Shift with a move key carries the cursor while the other
//! end stays (`line_edit`), the pointer selects by character, word or
//! line ([`units`], counted by [`clicks`]), and the next key acts on what
//! is selected.
//!
//! With a selection, a typed character replaces it; Backspace, Delete and
//! the word and line delete keys delete it; plain Left and Right drop it
//! with the cursor at its start or end. Any other key drops it and goes on
//! as it would without one.
//!
//! Invariant: a selection counts only while the cursor and the text's
//! length are what they were when it was made ([`LineSelection::range`]),
//! so text rewritten by anything but the keys (a history recall, a send,
//! a completion) leaves no stale selection behind.

pub(crate) mod clicks;
pub(crate) mod drag;
pub(crate) mod units;

use super::line_edit::atoms::cover;
use super::line_edit::LineEdit;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::ops::Range;

/// What of a line is selected: from `anchor` to the cursor, bytes of the
/// line's text on char boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LineSelection {
    anchor: usize,
    cursor: usize,
    len: usize,
}

impl LineSelection {
    /// From `anchor` to `cursor` of `text`, bytes on char boundaries.
    pub(crate) const fn new(anchor: usize, cursor: usize, text: &str) -> Self {
        Self {
            anchor,
            cursor,
            len: text.len(),
        }
    }

    /// The end that stays while the cursor moves.
    pub(crate) const fn anchor(&self) -> usize {
        self.anchor
    }

    /// The whole of `text`, the cursor at its end.
    pub(crate) const fn all(text: &str) -> Self {
        Self {
            anchor: 0,
            cursor: text.len(),
            len: text.len(),
        }
    }

    /// The selected bytes of `text`, whose cursor is at `cursor`; `None`
    /// when nothing is selected or the line changed since.
    pub(crate) fn range(&self, text: &str, cursor: usize) -> Option<Range<usize>> {
        if cursor != self.cursor || text.len() != self.len {
            return None;
        }
        let range = self.anchor.min(self.cursor)..self.anchor.max(self.cursor);
        let on_chars = text.is_char_boundary(range.start) && text.is_char_boundary(range.end);
        (on_chars && !range.is_empty()).then_some(range)
    }
}

/// Whether `key` selects the whole line: Ctrl+A, or Super+A where the
/// terminal or window reports Super (Cmd on macOS).
pub(crate) fn is_select_all_key(key: KeyEvent) -> bool {
    matches!(key.code, KeyCode::Char('a' | 'A'))
        && key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER)
        && !key.modifiers.contains(KeyModifiers::ALT)
}

/// The selection of `text` (cursor at `cursor`) that is current, if any.
pub(crate) fn selected(
    text: &str,
    cursor: usize,
    selection: Option<&LineSelection>,
) -> Option<Range<usize>> {
    selection.and_then(|selection| selection.range(text, cursor))
}

/// The end a selection grown from the cursor keeps: the current
/// selection's anchor, or else the cursor itself.
pub(crate) fn anchor_of(text: &str, cursor: usize, selection: Option<&LineSelection>) -> usize {
    selection
        .filter(|selection| selection.range(text, cursor).is_some())
        .map_or(cursor, LineSelection::anchor)
}

/// Apply `key` to `text` and its `selection` when it selects all or acts
/// on what is selected, the selection grown to take in each of `atoms`
/// it cuts ([`cover`]). Returns `None`, the selection dropped, for a key
/// that is to be handled as without one.
pub(crate) fn edit_selected(
    text: &mut String,
    cursor: &mut usize,
    selection: &mut Option<LineSelection>,
    key: KeyEvent,
    atoms: &[Range<usize>],
) -> Option<LineEdit> {
    if is_select_all_key(key) {
        *selection = (!text.is_empty()).then(|| LineSelection::all(text));
        *cursor = text.len();
        return Some(LineEdit::Moved);
    }
    let range = cover(selected(text, *cursor, selection.take().as_ref())?, atoms);
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let plain = !ctrl && !alt;
    match key.code {
        // Ctrl+Alt is AltGr on Windows, which types characters.
        KeyCode::Char(c) if ctrl == alt && !key.modifiers.contains(KeyModifiers::SUPER) => {
            let mut typed = [0; 4];
            replace(text, cursor, range, c.encode_utf8(&mut typed));
            Some(LineEdit::Changed)
        }
        KeyCode::Backspace | KeyCode::Delete => {
            replace(text, cursor, range, "");
            Some(LineEdit::Changed)
        }
        KeyCode::Char('w' | 'h' | 'u' | 'k') if ctrl => {
            replace(text, cursor, range, "");
            Some(LineEdit::Changed)
        }
        KeyCode::Char('d') if alt => {
            replace(text, cursor, range, "");
            Some(LineEdit::Changed)
        }
        KeyCode::Left if plain => {
            *cursor = range.start;
            Some(LineEdit::Moved)
        }
        KeyCode::Right if plain => {
            *cursor = range.end;
            Some(LineEdit::Moved)
        }
        _ => None,
    }
}

/// Put `with` in place of `range` of `text`, the cursor after it.
pub(crate) fn replace(text: &mut String, cursor: &mut usize, range: Range<usize>, with: &str) {
    let start = range.start;
    text.replace_range(range, with);
    *cursor = start + with.len();
}

#[cfg(test)]
mod tests;
