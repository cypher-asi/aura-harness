//! Lists: Enter continues one, and a paste into a numbered one is
//! renumbered to follow on.

use crate::edit::{Selection, TextChange, TextEdit};
use crate::markdown::{classify, BlockKind, ListMarker};
use std::ops::Range;

/// What Enter does at `selection`: in a list item or quote with text,
/// a new line with the next marker (numbers after it move up one); on an
/// empty item or quote line, the marker goes and the list ends;
/// anywhere else, a plain newline.
#[must_use]
pub fn enter(text: &str, selection: Selection) -> TextChange {
    let range = selection.range();
    let line = line_at(text, range.start);
    let body = &text[line.clone()];
    let (kind, marker) = classify(body);
    let marker_end = line.start + marker.end;
    let in_body = range.start >= marker_end && !marker.is_empty();
    let continued = match kind {
        BlockKind::ListItem(list) if in_body => Some(next_marker(body, list)),
        BlockKind::Quote if in_body => Some(body[..marker.end].to_owned()),
        _ => None,
    };
    let Some(next) = continued else {
        return newline(range, "\n");
    };
    if body[marker.end..].trim().is_empty() {
        return TextChange {
            edits: vec![TextEdit::delete(line.start..line.end)],
            selection: Selection::caret(line.start),
        };
    }
    let mut change = newline(range.clone(), &format!("\n{next}"));
    if let BlockKind::ListItem(list) = kind {
        if let Some(number) = list.number {
            let later = renumber_after(text, line.end, list, number.saturating_add(2));
            change
                .edits
                .extend(later.into_iter().filter(|e| e.range.start >= range.end));
        }
    }
    change
}

fn newline(range: Range<usize>, insert: &str) -> TextChange {
    TextChange {
        selection: Selection::caret(range.start + insert.len()),
        edits: vec![TextEdit::replace(range, insert)],
    }
}

/// The marker of the item after one marked `list` on `line`.
fn next_marker(line: &str, list: ListMarker) -> String {
    let indent = &line[..list.indent];
    let task = if list.task.is_some() { "[ ] " } else { "" };
    match list.number {
        Some(n) => format!("{indent}{}{} {task}", n.saturating_add(1), list.symbol),
        None => format!("{indent}{} {task}", list.symbol),
    }
}

/// Edits renumbering the numbered items at `list`'s indent after byte
/// `from` (the end of an item), the first to `first`; deeper lines are
/// passed over, and anything else ends the list.
fn renumber_after(text: &str, from: usize, list: ListMarker, first: u32) -> Vec<TextEdit> {
    let mut edits = Vec::new();
    let mut number = first;
    let mut at = from + 1;
    while at <= text.len() {
        let line = line_at(text, at);
        let body = &text[line.clone()];
        match classify(body).0 {
            BlockKind::ListItem(item) if item.indent > list.indent => {}
            BlockKind::ListItem(item) if item.indent == list.indent && item.number.is_some() => {
                let digits = body[item.indent..]
                    .bytes()
                    .take_while(u8::is_ascii_digit)
                    .count();
                let start = line.start + item.indent;
                edits.push(TextEdit::replace(start..start + digits, number.to_string()));
                number = number.saturating_add(1);
            }
            _ => break,
        }
        at = line.end + 1;
    }
    edits
}

/// What a paste of `pasted` over `selection` puts in: numbered items at
/// the paste's outer indent are renumbered to follow the numbered item
/// the paste lands after, when there is one.
#[must_use]
pub fn paste(text: &str, selection: Selection, pasted: &str) -> TextChange {
    let range = selection.range();
    let pasted = pasted.replace("\r\n", "\n");
    let renumbered = match context_number(text, range.start) {
        Some((indent, number)) => renumber_block(&pasted, indent, number.saturating_add(1)),
        None => pasted,
    };
    TextChange {
        selection: Selection::caret(range.start + renumbered.len()),
        edits: vec![TextEdit::replace(range, renumbered)],
    }
}

/// The indent and number of the numbered item a paste at `at` follows:
/// the item on the caret's line when the caret is past its marker, else
/// the one on the line before.
fn context_number(text: &str, at: usize) -> Option<(usize, u32)> {
    let line = line_at(text, at);
    if let (BlockKind::ListItem(item), marker) = classify(&text[line.clone()]) {
        if at >= line.start + marker.end {
            return item.number.map(|n| (item.indent, n));
        }
    }
    let prev = line_at(text, line.start.checked_sub(1)?);
    match classify(&text[prev]).0 {
        BlockKind::ListItem(item) => item.number.map(|n| (item.indent, n)),
        _ => None,
    }
}

/// `pasted` with its numbered items at `indent` numbered from `first`.
fn renumber_block(pasted: &str, indent: usize, first: u32) -> String {
    let mut number = first;
    let mut out = String::with_capacity(pasted.len() + 8);
    for (n, line) in pasted.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        match classify(line).0 {
            BlockKind::ListItem(item) if item.indent == indent && item.number.is_some() => {
                let digits = line[indent..]
                    .bytes()
                    .take_while(u8::is_ascii_digit)
                    .count();
                out.push_str(&line[..indent]);
                out.push_str(&number.to_string());
                out.push_str(&line[indent + digits..]);
                number = number.saturating_add(1);
            }
            _ => out.push_str(line),
        }
    }
    out
}

/// The bytes of the line holding byte `at`, without its newline.
pub(crate) fn line_at(text: &str, at: usize) -> Range<usize> {
    let at = at.min(text.len());
    let start = text[..at].rfind('\n').map_or(0, |nl| nl + 1);
    let end = text[at..].find('\n').map_or(text.len(), |nl| nl + at);
    start..end
}
