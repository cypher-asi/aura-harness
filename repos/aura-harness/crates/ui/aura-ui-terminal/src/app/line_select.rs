//! A selection in a line being edited: Ctrl+A (or Super+A) selects the
//! whole line, and the next key acts on what is selected.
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
mod tests {
    use super::*;

    const CTRL: KeyModifiers = KeyModifiers::CONTROL;
    const ALT: KeyModifiers = KeyModifiers::ALT;
    const NONE: KeyModifiers = KeyModifiers::NONE;

    /// `text` all selected, then `key`: the text, the cursor and whether
    /// a selection is left.
    fn after(text: &str, code: KeyCode, modifiers: KeyModifiers) -> (String, usize, bool) {
        let (mut text, mut cursor, mut selection) = (text.to_string(), 0, None);
        let ctrl_a = KeyEvent::new(KeyCode::Char('a'), CTRL);
        edit_selected(&mut text, &mut cursor, &mut selection, ctrl_a, &[]);
        let key = KeyEvent::new(code, modifiers);
        if edit_selected(&mut text, &mut cursor, &mut selection, key, &[]).is_none() {
            assert!(selection.is_none(), "a key that passes drops the selection");
        }
        let left = selected(&text, cursor, selection.as_ref()).is_some();
        (text, cursor, left)
    }

    #[test]
    fn ctrl_a_and_super_a_select_the_whole_line() {
        for modifiers in [CTRL, KeyModifiers::SUPER, CTRL | KeyModifiers::SHIFT] {
            let (mut text, mut cursor, mut selection) = ("héllo".to_string(), 1, None);
            let key = KeyEvent::new(KeyCode::Char('a'), modifiers);
            let edit = edit_selected(&mut text, &mut cursor, &mut selection, key, &[]);
            assert_eq!(edit, Some(LineEdit::Moved), "{modifiers:?}");
            assert_eq!(cursor, text.len());
            assert_eq!(selected(&text, cursor, selection.as_ref()), Some(0..6));
        }
    }

    #[test]
    fn an_empty_line_selects_nothing() {
        let (text, _, left) = after("", KeyCode::Left, NONE);
        assert_eq!((text.as_str(), left), ("", false));
    }

    #[test]
    fn keys_on_a_selection() {
        let cases = [
            (KeyCode::Char('x'), NONE, "x", 1),
            (KeyCode::Char('é'), NONE, "é", 2),
            (KeyCode::Backspace, NONE, "", 0),
            (KeyCode::Delete, NONE, "", 0),
            (KeyCode::Backspace, CTRL, "", 0),
            (KeyCode::Delete, ALT, "", 0),
            (KeyCode::Char('w'), CTRL, "", 0),
            (KeyCode::Char('h'), CTRL, "", 0),
            (KeyCode::Char('u'), CTRL, "", 0),
            (KeyCode::Char('k'), CTRL, "", 0),
            (KeyCode::Char('d'), ALT, "", 0),
            (KeyCode::Left, NONE, "one two", 0),
            (KeyCode::Right, NONE, "one two", 7),
        ];
        for (code, modifiers, text, cursor) in cases {
            assert_eq!(
                after("one two", code, modifiers),
                (text.to_string(), cursor, false),
                "{code:?} {modifiers:?}"
            );
        }
    }

    #[test]
    fn other_keys_pass_on_and_drop_the_selection() {
        for (code, modifiers) in [
            (KeyCode::Up, NONE),
            (KeyCode::Left, CTRL),
            (KeyCode::Home, NONE),
            (KeyCode::Char('c'), CTRL),
        ] {
            let (mut text, mut cursor) = ("abc".to_string(), 3);
            let mut selection = Some(LineSelection::all(&text));
            let key = KeyEvent::new(code, modifiers);
            assert_eq!(
                edit_selected(&mut text, &mut cursor, &mut selection, key, &[]),
                None
            );
            assert_eq!((text.as_str(), cursor, selection), ("abc", 3, None));
        }
    }

    #[test]
    fn a_stale_selection_counts_as_none() {
        let selection = LineSelection::all("abc");
        assert_eq!(selection.range("abc", 3), Some(0..3));
        assert_eq!(selection.range("abc", 1), None, "the cursor moved");
        assert_eq!(selection.range("abcd", 3), None, "the text grew");
        let (mut text, mut cursor, mut held) = ("abcd".to_string(), 3, Some(selection));
        let key = KeyEvent::new(KeyCode::Char('x'), NONE);
        assert_eq!(
            edit_selected(&mut text, &mut cursor, &mut held, key, &[]),
            None
        );
        assert_eq!(held, None);
    }
}
