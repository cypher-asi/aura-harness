//! The editor's Markdown commands, as textcat has them: Enter continues
//! a list (or ends it on an empty item), a paste into a numbered list is
//! renumbered, a click on a task's box toggles it, and Ctrl+B, Ctrl+I,
//! Ctrl+U and Ctrl+E wrap the selection in `**`, `*`, `<u>` and `` ` ``
//! (or unwrap it when it is wrapped already).
//!
//! Each returns a [`TextChange`]: edits of the text as it was and the
//! selection after, which the editor applies as one undo step.

mod lists;

#[cfg(test)]
mod tests;

pub use lists::{enter, paste};

use crate::edit::{Selection, TextChange, TextEdit};
use crate::markdown::{classify, BlockKind};

/// What a wrapping command puts around the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrap {
    /// `**`: Ctrl+B
    Bold,
    /// `*`: Ctrl+I
    Italic,
    /// `<u>` and `</u>`: Ctrl+U
    Underline,
    /// `` ` ``: Ctrl+E
    Code,
    /// `~~`
    Strike,
}

impl Wrap {
    /// What opens and what closes it.
    #[must_use]
    pub const fn markers(self) -> (&'static str, &'static str) {
        match self {
            Self::Bold => ("**", "**"),
            Self::Italic => ("*", "*"),
            Self::Underline => ("<u>", "</u>"),
            Self::Code => ("`", "`"),
            Self::Strike => ("~~", "~~"),
        }
    }
}

/// Wrap the selection in `wrap`'s markers, or take them away when they
/// are right around it or at its ends. With nothing selected, the
/// markers go in with the caret between them.
#[must_use]
pub fn toggle_wrap(text: &str, selection: Selection, wrap: Wrap) -> TextChange {
    let (open, close) = wrap.markers();
    let range = selection.range();
    let (start, end) = (range.start, range.end);
    let before = start
        .checked_sub(open.len())
        .and_then(|at| text.get(at..start));
    let after = text.get(end..end + close.len());
    if before == Some(open)
        && after == Some(close)
        && !(wrap == Wrap::Italic && is_bold(text, start, end))
    {
        return TextChange {
            edits: vec![
                TextEdit::delete(start - open.len()..start),
                TextEdit::delete(end..end + close.len()),
            ],
            selection: Selection::new(start - open.len(), end - open.len()),
        };
    }
    let inner = &text[start..end];
    if inner.len() >= open.len() + close.len() && inner.starts_with(open) && inner.ends_with(close)
    {
        return TextChange {
            edits: vec![
                TextEdit::delete(start..start + open.len()),
                TextEdit::delete(end - close.len()..end),
            ],
            selection: Selection::new(start, end - open.len() - close.len()),
        };
    }
    TextChange {
        edits: vec![TextEdit::insert(start, open), TextEdit::insert(end, close)],
        selection: Selection::new(start + open.len(), end + open.len()),
    }
}

/// Whether `start..end` sits inside `**` on both sides, so an italic
/// toggle must wrap rather than eat half of the bold.
fn is_bold(text: &str, start: usize, end: usize) -> bool {
    let before = start.checked_sub(2).and_then(|at| text.get(at..start));
    before == Some("**") && text.get(end..end + 2) == Some("**")
}

/// Tick or untick the task on the line holding byte `at`; `None` when
/// that line isn't a task.
#[must_use]
pub fn toggle_task(text: &str, at: usize, selection: Selection) -> Option<TextChange> {
    let line_start = text[..at.min(text.len())]
        .rfind('\n')
        .map_or(0, |nl| nl + 1);
    let line_end = text[line_start..]
        .find('\n')
        .map_or(text.len(), |nl| nl + line_start);
    let line = &text[line_start..line_end];
    let (BlockKind::ListItem(marker), range) = classify(line) else {
        return None;
    };
    let done = marker.task?;
    let box_start = line_start + text[line_start..line_start + range.end].rfind('[')?;
    let tick = if done { " " } else { "x" };
    Some(TextChange {
        edits: vec![TextEdit::replace(box_start + 1..box_start + 2, tick)],
        selection,
    })
}
