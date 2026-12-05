//! Readline-style editing of the input line.
//!
//! `cursor_pos` is a byte offset into `input` and always sits on a char
//! boundary.

pub(crate) mod atoms;

use super::line_select::{anchor_of, edit_selected, LineSelection};
use super::App;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::ops::Range;

/// What an editing key did to the input line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LineEdit {
    /// Only the cursor moved.
    Moved,
    /// The text changed.
    Changed,
}

impl App {
    /// Apply `key` to the input line if it is an editing key:
    ///
    /// - Left/Right, Ctrl+B/F: move by a character
    /// - Ctrl or Alt + Left/Right, Alt+B/F: move by a word
    /// - Home/End, Ctrl+E: jump to the start or end
    /// - Ctrl+A or Super+A: select the whole line (see `line_select`)
    /// - Shift with any of the moves above: select from where the cursor
    ///   was, or grow or shrink the selection
    /// - Backspace/Delete: delete a character
    /// - Ctrl or Alt + Backspace, Ctrl+W, Ctrl+H: delete the word before the
    ///   cursor (terminals send Ctrl+Backspace as Ctrl+H)
    /// - Ctrl or Alt + Delete, Alt+D: delete the word after the cursor
    /// - Ctrl+U/K: delete to the start or end
    ///
    /// The draft's attachment tokens edit as one character each
    /// ([`atoms`]), and a token an edit deletes takes its attachment.
    pub(super) fn edit_input(&mut self, key: KeyEvent) -> Option<LineEdit> {
        let atoms = self.input_token_atoms();
        let input = &mut self.input;
        let edit = edit_line_around(
            &mut input.text,
            &mut input.cursor_pos,
            &mut input.selection,
            key,
            &atoms,
        );
        if edit == Some(LineEdit::Changed) {
            self.prune_deleted_tokens();
        }
        edit
    }

    /// Break the input line at the cursor.
    pub(super) fn insert_newline(&mut self) {
        let pos = self.input.cursor_pos.min(self.input.text.len());
        self.input.text.insert(pos, '\n');
        self.input.cursor_pos = pos + 1;
    }

    /// Move the cursor to the same column on the row above (`up`) or
    /// below, following the rows the input box drew last frame, so a
    /// long wrapped line is walked row by row like any other. Before the
    /// box is drawn it goes by the typed lines instead. Returns `false`,
    /// leaving the cursor where it was, when there is no row that way, so
    /// the key can recall history instead.
    pub(super) fn move_cursor_line(&mut self, up: bool) -> bool {
        let pos = self.input.cursor_pos.min(self.input.text.len());
        let target = match self.areas.input_wrap {
            Some(width) => {
                let offset = self.input.text[..pos].chars().count();
                crate::input_wrap::row_move(&self.input.text, width, offset, up).map(|offset| {
                    self.input
                        .text
                        .char_indices()
                        .nth(offset)
                        .map_or(self.input.text.len(), |(i, _)| i)
                })
            }
            None if up => line_above(&self.input.text, pos),
            None => line_below(&self.input.text, pos),
        };
        match target {
            Some(target) => {
                self.input.cursor_pos = atoms::nearest_edge(target, &self.input_token_atoms());
                true
            }
            None => false,
        }
    }
}

/// Apply `key` to `text`, whose cursor is the byte offset `cursor` and
/// what is selected `selection`, if it is an editing key; see
/// [`App::edit_input`] for the keys. Any line, not only the input line,
/// edits this way.
pub(super) fn edit_line(
    text: &mut String,
    cursor: &mut usize,
    selection: &mut Option<LineSelection>,
    key: KeyEvent,
) -> Option<LineEdit> {
    edit_line_around(text, cursor, selection, key, &[])
}

/// [`edit_line`], with `atoms` (sorted byte ranges of `text`, see
/// [`atoms`]) edited as one character each: a move or delete that would
/// stop inside one takes all of it, and typing lands at an edge.
pub(super) fn edit_line_around(
    text: &mut String,
    cursor: &mut usize,
    selection: &mut Option<LineSelection>,
    key: KeyEvent,
    atoms: &[Range<usize>],
) -> Option<LineEdit> {
    if let Some(edit) = extend_selection(text, cursor, selection, key, atoms) {
        return Some(edit);
    }
    if let Some(edit) = edit_selected(text, cursor, selection, key, atoms) {
        return Some(edit);
    }
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let len = text.len();
    let pos = atoms::nearest_edge((*cursor).min(len), atoms);
    let line = text.as_str();
    let (target, delete) = match key.code {
        // Ctrl+Alt is AltGr on Windows, which types characters.
        KeyCode::Char(c) if ctrl == alt => {
            text.insert(pos, c);
            *cursor = pos + c.len_utf8();
            return Some(LineEdit::Changed);
        }
        KeyCode::Char('b') if ctrl => (prev_char(line, pos), false),
        KeyCode::Char('f') if ctrl => (next_char(line, pos), false),
        KeyCode::Left | KeyCode::Char('b') if ctrl || alt => (prev_word(line, pos), false),
        KeyCode::Right | KeyCode::Char('f') if ctrl || alt => (next_word(line, pos), false),
        KeyCode::Left => (prev_char(line, pos), false),
        KeyCode::Right => (next_char(line, pos), false),
        KeyCode::Home => (0, false),
        KeyCode::End => (len, false),
        KeyCode::Char('e') if ctrl => (len, false),
        KeyCode::Backspace if ctrl || alt => (prev_word(line, pos), true),
        KeyCode::Char('w' | 'h') if ctrl => (prev_word(line, pos), true),
        KeyCode::Backspace => (prev_char(line, pos), true),
        KeyCode::Delete if ctrl || alt => (next_word(line, pos), true),
        KeyCode::Char('d') if alt => (next_word(line, pos), true),
        KeyCode::Delete => (next_char(line, pos), true),
        KeyCode::Char('u') if ctrl => (0, true),
        KeyCode::Char('k') if ctrl => (len, true),
        _ => return None,
    };
    let target = atoms::snap(target, pos, atoms);
    let (start, end) = (target.min(pos), target.max(pos));
    if !delete || start == end {
        *cursor = target;
        return Some(LineEdit::Moved);
    }
    text.replace_range(start..end, "");
    *cursor = start;
    Some(LineEdit::Changed)
}

/// Shift with Left, Right, Home or End (and Ctrl or Alt, by a word): the
/// move the key makes without Shift, the selection's other end staying
/// where it was, or where the cursor was when nothing was selected.
fn extend_selection(
    text: &mut String,
    cursor: &mut usize,
    selection: &mut Option<LineSelection>,
    key: KeyEvent,
    atoms: &[Range<usize>],
) -> Option<LineEdit> {
    let moves = matches!(
        key.code,
        KeyCode::Left | KeyCode::Right | KeyCode::Home | KeyCode::End
    );
    if !moves
        || !key.modifiers.contains(KeyModifiers::SHIFT)
        || key.modifiers.contains(KeyModifiers::SUPER)
    {
        return None;
    }
    let anchor = anchor_of(text, *cursor, selection.as_ref());
    let plain = KeyEvent::new(key.code, key.modifiers - KeyModifiers::SHIFT);
    edit_line_around(text, cursor, &mut None, plain, atoms)?;
    *selection = (anchor != *cursor).then(|| LineSelection::new(anchor, *cursor, text));
    Some(LineEdit::Moved)
}

/// Whether `key` asks for a line break rather than a send: Shift+Enter
/// where the terminal reports it, and Alt+Enter and Ctrl+J for those that
/// cannot tell Shift+Enter from Enter (in raw mode a typed line feed
/// arrives as Ctrl+J). Ctrl+Enter is left alone; it sends.
pub(super) fn is_newline_key(key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Enter => {
            key.modifiers
                .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT)
                && !key.modifiers.contains(KeyModifiers::CONTROL)
        }
        KeyCode::Char('j') => key.modifiers == KeyModifiers::CONTROL,
        _ => false,
    }
}

/// Byte offset of the start of the line holding `pos`.
fn line_start(text: &str, pos: usize) -> usize {
    text[..pos].rfind('\n').map_or(0, |i| i + 1)
}

/// Byte offset of the `col`-th char of `line`, or its end when it is
/// shorter.
fn column_offset(line: &str, col: usize) -> usize {
    line.char_indices().nth(col).map_or(line.len(), |(i, _)| i)
}

/// Cursor on the line above `pos`, at the same char column or the end of
/// that line when it is shorter. `None` on the first line.
fn line_above(text: &str, pos: usize) -> Option<usize> {
    let start = line_start(text, pos);
    let above_end = start.checked_sub(1)?;
    let col = text[start..pos].chars().count();
    let above_start = line_start(text, above_end);
    Some(above_start + column_offset(&text[above_start..above_end], col))
}

/// Cursor on the line below `pos`, as [`line_above`]. `None` on the last
/// line.
fn line_below(text: &str, pos: usize) -> Option<usize> {
    let below_start = pos + text[pos..].find('\n')? + 1;
    let col = text[line_start(text, pos)..pos].chars().count();
    let below_end = text[below_start..]
        .find('\n')
        .map_or(text.len(), |i| below_start + i);
    Some(below_start + column_offset(&text[below_start..below_end], col))
}

fn prev_char(text: &str, pos: usize) -> usize {
    text[..pos].char_indices().next_back().map_or(0, |(i, _)| i)
}

fn next_char(text: &str, pos: usize) -> usize {
    text[pos..]
        .chars()
        .next()
        .map_or(pos, |c| pos + c.len_utf8())
}

/// Letters, digits and `_` form words; other non-blank characters form
/// runs of their own, so `src/main.rs` is five stops.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn same_class(a: char, b: char) -> bool {
    is_word_char(a) == is_word_char(b)
}

/// Start of the word before `pos`, skipping blanks first.
fn prev_word(text: &str, pos: usize) -> usize {
    let mut chars = text[..pos].char_indices().rev().peekable();
    while chars.next_if(|(_, c)| c.is_whitespace()).is_some() {}
    let Some(&(mut start, first)) = chars.peek() else {
        return 0;
    };
    while let Some((i, _)) = chars.next_if(|(_, c)| !c.is_whitespace() && same_class(*c, first)) {
        start = i;
    }
    start
}

/// End of the word after `pos`, skipping blanks first.
fn next_word(text: &str, pos: usize) -> usize {
    let mut chars = text[pos..].char_indices().peekable();
    while chars.next_if(|(_, c)| c.is_whitespace()).is_some() {}
    let Some(&(_, first)) = chars.peek() else {
        return text.len();
    };
    let mut end = text.len();
    for (i, c) in chars {
        if c.is_whitespace() || !same_class(c, first) {
            end = pos + i;
            break;
        }
    }
    end
}

#[cfg(test)]
mod tests;
