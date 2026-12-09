//! Typing into Notes through an input method (the desktop's IME).
//!
//! The front end sets what the input method is composing with
//! [`App::set_input_composing`], whoever has the keys. While one of
//! Notes' own fields has them (the note's editor, the search row or a
//! name field) the composition shows there and not in the chat's input:
//!
//! - In the editor it is drawn inside the text at the caret, underlined,
//!   wrapping with the rows around it, with the caret at the
//!   composition's own caret. Nothing is in the note until the input
//!   method commits, which types it as keys; undo, autosave and the
//!   session never see the composition.
//! - In the search row and a name field it shows before the `▏`.
//!
//! [`App::text_caret`] says where that caret was drawn, so the front end
//! puts the input method's candidate window under it.

use super::{App, NotesFocus, OpenNote};
use crate::app::shell::ShellApp;
use crate::app::Composing;
use aura_core_notes::settings::MarkdownMode;
use ratatui::layout::Rect;
use std::ops::Range;
use zui::kit::{Edit, Origin, Span, TextAreaProps, TextAreaState, Transaction};

/// The class of composed text in the editor: underlined.
pub(crate) const COMPOSING: &str = "notes-composing";

/// Which of Notes' own fields takes typed text now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotesTyping {
    /// The note's editor
    Editor,
    /// The search row, or a name field drawn in its place
    Search,
}

impl App {
    /// Which of Notes' fields takes typed text: Notes in front with no
    /// modal, and the editor (holding a note it may change), the search
    /// row or a name field having the keys.
    pub(crate) fn notes_typing(&self) -> Option<NotesTyping> {
        if self.shell.app != ShellApp::Notes || self.modal().is_some() {
            return None;
        }
        let notes = &self.shell.notes;
        match notes.focus {
            NotesFocus::Search | NotesFocus::Field(_) => Some(NotesTyping::Search),
            NotesFocus::Editor => notes
                .note
                .as_ref()
                .filter(|open| open.editable())
                .map(|_| NotesTyping::Editor),
            NotesFocus::List | NotesFocus::Sidekick => None,
        }
    }

    /// The cell of the caret of the field drawn in cells that takes typed
    /// text, as last drawn: Notes' editor, its search row or a name
    /// field. A front end with an input method allows it there and puts
    /// its candidate window under this cell.
    #[must_use]
    pub fn text_caret(&self) -> Option<Rect> {
        self.notes_typing().and(self.shell.notes.caret)
    }

    /// What an input method composes into Notes' field with the keys.
    pub(crate) fn notes_composing(&self) -> Option<&Composing> {
        self.notes_typing()?;
        self.composing()
    }
}

impl OpenNote {
    /// Whether the user may change the note's text.
    pub(crate) fn editable(&self) -> bool {
        !self.view.meta.read_only && self.conflict.is_none() && !self.removed
    }

    /// The editor and its decorations as drawn while `composing` is
    /// being composed at the caret: the composition put in a copy of the
    /// text, marked [`COMPOSING`], with the caret at its own caret and
    /// scrolled into view in `props`. The note itself is left as it is.
    pub(crate) fn composed(
        &self,
        composing: &Composing,
        mode: MarkdownMode,
        props: &TextAreaProps,
    ) -> Composed {
        let mut editor = self.editor.clone();
        let selection = editor.selection();
        let start = selection.start;
        let caret = start + composing.cursor;
        let tx = Transaction {
            edits: vec![Edit {
                range: selection,
                insert: composing.text.clone(),
            }],
            anchor: caret,
            head: caret,
        };
        editor.apply(&tx, Origin::Command);
        let mut decorations = super::preview::decorations(
            editor.text(),
            mode == MarkdownMode::LivePreview,
        );
        // Markers inside the composition stay shown: it isn't text yet.
        let range = start..start + composing.text.len();
        decorations
            .hidden
            .retain(|hidden| hidden.range.end <= range.start || hidden.range.start >= range.end);
        decorations.spans.push(Span {
            range: range.clone(),
            class: COMPOSING,
        });
        let mut props = props.clone();
        props.decorations = decorations;
        editor.scroll_to_caret(&props);
        Composed {
            editor,
            props,
            range,
        }
    }
}

/// The editor as drawn while text is composed ([`OpenNote::composed`]).
pub(crate) struct Composed {
    /// A copy of the editor with the composition in its text
    pub(crate) editor: TextAreaState,
    /// Its props: the decorations of the composed text
    pub(crate) props: TextAreaProps,
    /// The composition's bytes in the copy's text
    pub(crate) range: Range<usize>,
}

impl Composed {
    /// The cells the composition covers, each row's `(row, columns)`,
    /// counted from the editor's top-left cell as scrolled.
    pub(crate) fn cells(&mut self) -> Vec<(usize, Range<usize>)> {
        let (anchor, head) = (self.range.start, self.editor.caret());
        let at = |editor: &mut TextAreaState, byte: usize| {
            editor.set_selection(byte, byte);
            editor.caret_cell(&self.props)
        };
        let start = at(&mut self.editor, self.range.start);
        let end = at(&mut self.editor, self.range.end);
        self.editor.set_selection(anchor, head);
        let (Some((first, from)), Some((last, to))) = (start, end) else {
            return Vec::new();
        };
        let width = self.props.columns.max(1);
        let scroll = self.editor.scroll;
        (first..=last)
            .filter(|row| *row >= scroll)
            .map(|row| {
                let left = if row == first { from } else { 0 };
                let right = if row == last { to } else { width };
                (row - scroll, left..right)
            })
            .collect()
    }
}

/// `text` with what is being composed shown at its end, before the `▏`
/// a typed field ends with.
#[must_use]
pub(crate) fn with_composing(text: &str, composing: Option<&str>) -> String {
    match composing {
        Some(composing) => format!("{text}{composing}"),
        None => text.to_owned(),
    }
}
