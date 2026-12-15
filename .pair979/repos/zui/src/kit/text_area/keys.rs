//! The keyboard: typing, deleting, moving and selecting, undo and redo.
//! Every move steps over a hidden range as one unit.

use super::layout::{self, VisualRow};
use super::{Edit, Origin, TextAreaMessage, TextAreaProps, TextAreaState, Transaction};
use crate::event::{Key as KeyPress, KeyCode};

/// Insert `typed` over the selection, the caret after it.
pub(super) fn insert(
    state: &mut TextAreaState,
    typed: &str,
    origin: Origin,
) -> Option<TextAreaMessage> {
    let typed: String = typed
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    let range = state.selection();
    if typed.is_empty() && range.is_empty() {
        return None;
    }
    let caret = range.start + typed.len();
    let tx = Transaction {
        edits: vec![Edit {
            range,
            insert: typed,
        }],
        anchor: caret,
        head: caret,
    };
    edit(state, tx, origin)
}

fn edit(state: &mut TextAreaState, tx: Transaction, origin: Origin) -> Option<TextAreaMessage> {
    state
        .apply(&tx, origin)
        .then_some(TextAreaMessage::Edited(tx))
}

/// Handle `key` while focused.
pub(super) fn on_key(
    props: &TextAreaProps,
    state: &mut TextAreaState,
    key: KeyPress,
) -> Option<TextAreaMessage> {
    let ctrl = key.modifiers.ctrl || key.modifiers.meta;
    match key.code {
        KeyCode::Char(c) if ctrl => command(props, state, c, key.modifiers.shift),
        _ if props.read_only => moved(props, state, key),
        KeyCode::Enter => insert(state, "\n", Origin::Command),
        KeyCode::Tab => insert(state, "\t", Origin::Typing),
        KeyCode::Backspace | KeyCode::Delete => remove(props, state, key),
        _ => moved(props, state, key),
    }
}

/// Ctrl with `c`: select all, undo, redo.
fn command(
    props: &TextAreaProps,
    state: &mut TextAreaState,
    c: char,
    shift: bool,
) -> Option<TextAreaMessage> {
    let tx = match c.to_ascii_lowercase() {
        'a' => {
            let end = state.buffer.len();
            state.set_selection(0, end);
            return Some(TextAreaMessage::Moved);
        }
        'z' if !props.read_only && shift => state.redo(),
        'z' if !props.read_only => state.undo(),
        'y' if !props.read_only => state.redo(),
        _ => None,
    }?;
    Some(TextAreaMessage::Edited(tx))
}

/// Backspace or Delete: the selection, else a char (a word with Ctrl or
/// Alt) or a hidden range whole.
fn remove(
    props: &TextAreaProps,
    state: &mut TextAreaState,
    key: KeyPress,
) -> Option<TextAreaMessage> {
    let mut range = state.selection();
    if range.is_empty() {
        let back = key.code == KeyCode::Backspace;
        let word = key.modifiers.ctrl || key.modifiers.alt;
        let to = step(props, state, state.caret, back, word);
        range = to.min(state.caret)..to.max(state.caret);
    }
    if range.is_empty() {
        return None;
    }
    let tx = Transaction {
        anchor: range.start,
        head: range.start,
        edits: vec![Edit {
            range,
            insert: String::new(),
        }],
    };
    edit(state, tx, Origin::Command)
}

/// A move key: where the caret goes, extending with Shift.
fn moved(
    props: &TextAreaProps,
    state: &mut TextAreaState,
    key: KeyPress,
) -> Option<TextAreaMessage> {
    let word = key.modifiers.ctrl || key.modifiers.alt;
    let extend = key.modifiers.shift;
    let caret = state.caret;
    let selection = state.selection();
    let vertical = matches!(
        key.code,
        KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown
    );
    let to = match key.code {
        KeyCode::Left if !extend && !selection.is_empty() => selection.start,
        KeyCode::Right if !extend && !selection.is_empty() => selection.end,
        KeyCode::Left => step(props, state, caret, true, word),
        KeyCode::Right => step(props, state, caret, false, word),
        KeyCode::Up => vertical_move(props, state, -1),
        KeyCode::Down => vertical_move(props, state, 1),
        KeyCode::PageUp => vertical_move(props, state, -page(props)),
        KeyCode::PageDown => vertical_move(props, state, page(props)),
        KeyCode::Home if word => 0,
        KeyCode::End if word => state.buffer.len(),
        KeyCode::Home => row_end(props, state, false),
        KeyCode::End => row_end(props, state, true),
        _ => return None,
    };
    let preferred = state.preferred;
    let anchor = if extend {
        state.anchor.unwrap_or(caret)
    } else {
        to
    };
    state.set_selection(anchor, to);
    if vertical {
        state.preferred = preferred;
    }
    Some(TextAreaMessage::Moved)
}

fn page(props: &TextAreaProps) -> isize {
    props.rows.max(1).cast_signed()
}

/// One char (or word) back or on from `at`, a hidden range whole.
pub(super) fn step(
    props: &TextAreaProps,
    state: &TextAreaState,
    at: usize,
    back: bool,
    word: bool,
) -> usize {
    let hidden = &props.decorations.hidden;
    if let Some(h) = hidden.iter().find(|h| {
        if back {
            h.range.end == at
        } else {
            h.range.start == at
        }
    }) {
        return if back { h.range.start } else { h.range.end };
    }
    let to = match (back, word) {
        (true, true) => state.buffer.word_back(at),
        (true, false) => state.buffer.prev(at),
        (false, true) => state.buffer.word_on(at),
        (false, false) => state.buffer.next(at),
    };
    snap(props, to, back)
}

/// `at`, moved out of any hidden range it is inside, to the start going
/// back and the end going on.
pub(super) fn snap(props: &TextAreaProps, at: usize, back: bool) -> usize {
    props
        .decorations
        .hidden
        .iter()
        .find(|h| h.range.start < at && at < h.range.end)
        .map_or(at, |h| if back { h.range.start } else { h.range.end })
}

/// `rows` visual rows up (negative) or down, at the preferred column.
fn vertical_move(props: &TextAreaProps, state: &mut TextAreaState, rows: isize) -> usize {
    let all = state.rows(props);
    let here = layout::row_of(&all, state.caret);
    let Some(row) = all.get(here) else {
        return state.caret;
    };
    let column = state
        .preferred
        .unwrap_or_else(|| layout::column_of(&state.buffer, props, row, state.caret));
    state.preferred = Some(column);
    let target = here
        .saturating_add_signed(rows)
        .min(all.len().saturating_sub(1));
    if target == here {
        return if rows < 0 { 0 } else { state.buffer.len() };
    }
    let row: &VisualRow = &all[target];
    layout::offset_in(&state.buffer, props, row, column)
}

/// The start (or end) of the caret's visual row.
fn row_end(props: &TextAreaProps, state: &TextAreaState, end: bool) -> usize {
    let all = state.rows(props);
    all.get(layout::row_of(&all, state.caret))
        .map_or(state.caret, |row| {
            if end {
                row.range.end
            } else {
                row.range.start
            }
        })
}
