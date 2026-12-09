//! The selection toolbar: while text is selected in the note, a row of
//! buttons floats over the selection's first row (under its last when
//! the first is the editor's top row): bold, italic, underline and code
//! (as Ctrl+B, Ctrl+I, Ctrl+U and Ctrl+E), copy, and Ask, which opens
//! the note's sidekick with the selection quoted in its input box.
//!
//! The renderer places it ([`toolbar_place`]) and records where each
//! button went; a click there is the toolbar's before the editor's.

use super::{App, NotesFocus, NotesState};
use aura_core_notes::commands::{toggle_wrap, Wrap};
use ratatui::layout::Rect;
use zui::kit::{TextAreaProps, TextAreaState};

/// The class of the toolbar's row.
pub(crate) const BAR: &str = "notes-toolbar";
/// The class of a toolbar button.
pub(crate) const BUTTON: &str = "notes-toolbar-button";

/// What a toolbar button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToolbarAction {
    /// Wrap the selection, or unwrap it
    Wrap(Wrap),
    /// Copy the selection
    Copy,
    /// Ask the sidekick about the selection
    Ask,
}

/// The buttons, left to right, with their labels.
pub(crate) const BUTTONS: [(&str, ToolbarAction); 6] = [
    ("B", ToolbarAction::Wrap(Wrap::Bold)),
    ("I", ToolbarAction::Wrap(Wrap::Italic)),
    ("U", ToolbarAction::Wrap(Wrap::Underline)),
    ("</>", ToolbarAction::Wrap(Wrap::Code)),
    ("Copy", ToolbarAction::Copy),
    ("Ask", ToolbarAction::Ask),
];

/// A button's label as drawn: a blank each side.
#[must_use]
pub(crate) fn button_text(label: &str) -> String {
    format!(" {label} ")
}

/// The cells each button takes, from the toolbar's left, and its whole
/// width.
#[must_use]
pub(crate) fn button_spans() -> (Vec<(u16, u16, ToolbarAction)>, u16) {
    let mut x = 0;
    let spans = BUTTONS
        .iter()
        .map(|(label, action)| {
            let width = u16::try_from(button_text(label).chars().count()).unwrap_or(0);
            let span = (x, width, *action);
            x += width;
            span
        })
        .collect();
    (spans, x)
}

/// Where the toolbar goes for the selection of `state` laid out by
/// `props` in the editor drawn at `editor`: a row over the selection's
/// first row, or under its last when that is the top; `None` with no
/// selection, or none of it on screen.
#[must_use]
pub(crate) fn toolbar_place(
    state: &TextAreaState,
    props: &TextAreaProps,
    editor: Rect,
) -> Option<Rect> {
    let selection = state.selection();
    if selection.is_empty() {
        return None;
    }
    let rows = state.rows(props);
    let row_of = |byte: usize| rows.iter().rposition(|row| row.range.start <= byte);
    let first = row_of(selection.start)?;
    let last = row_of(selection.end.saturating_sub(1)).unwrap_or(first);
    let on_screen = |row: usize| row.checked_sub(state.scroll);
    let height = usize::from(editor.height);
    let y = match (on_screen(first), on_screen(last)) {
        (Some(top), _) if top >= 1 && top < height => top - 1,
        (_, Some(bottom)) if bottom + 1 < height => bottom + 1,
        _ => return None,
    };
    let column = rows.get(first).map_or(0, |row| {
        let before = state.text().get(row.range.start..selection.start);
        before.map_or(0, unicode_width::UnicodeWidthStr::width)
    });
    let (_, width) = button_spans();
    let width = width.min(editor.width);
    let column = u16::try_from(column).unwrap_or(u16::MAX);
    let x = editor.x + column.min(editor.width - width);
    Some(Rect {
        x,
        y: editor.y + u16::try_from(y).ok()?,
        width,
        height: 1,
    })
}

impl NotesState {
    /// The toolbar button at a screen cell, as last drawn.
    pub(crate) fn toolbar_at(&self, column: u16, row: u16) -> Option<ToolbarAction> {
        self.toolbar
            .iter()
            .find(|(rect, _)| crate::app::contains(Some(*rect), column, row))
            .map(|(_, action)| *action)
    }
}

impl App {
    /// Whether the toolbar shows: text selected in a note the user may
    /// change, the keys in the note, nothing being composed.
    pub(crate) fn toolbar_shown(&self) -> bool {
        let notes = &self.shell.notes;
        notes.focus == NotesFocus::Editor
            && self.notes_composing().is_none()
            && notes
                .note
                .as_ref()
                .is_some_and(|open| open.editable() && !open.editor.selection().is_empty())
    }

    /// A button of the toolbar pressed.
    pub(crate) fn run_toolbar(&mut self, action: ToolbarAction) {
        match action {
            ToolbarAction::Wrap(wrap) => {
                self.command(|text, selection| Some(toggle_wrap(text, selection, wrap)));
            }
            ToolbarAction::Copy => self.copy_note_selection(),
            ToolbarAction::Ask => self.ask_about_selection(),
        }
        self.request_redraw();
    }

    /// The note's selected text, if any.
    fn note_selection(&self) -> Option<String> {
        let open = self.shell.notes.note.as_ref()?;
        let range = open.editor.selection();
        let text = open.editor.text().get(range)?;
        (!text.is_empty()).then(|| text.to_owned())
    }

    fn copy_note_selection(&mut self) {
        if let Some(text) = self.note_selection() {
            self.select.copy_pending_text = Some(text);
            self.select.copy_label = Some("the selection".to_owned());
        }
    }

    /// Open the note's chat with the selection quoted in its input box.
    fn ask_about_selection(&mut self) {
        let Some(text) = self.note_selection() else {
            return;
        };
        let quote: String = text.lines().map(|line| format!("> {line}\n")).collect();
        self.shell.notes.side.quote = Some(format!("{quote}\n"));
        // A chat being started takes it once it shows.
        self.open_sidekick();
        self.take_sidekick_quote();
    }

    /// Put a quote Ask left waiting in the chat's input box, once the
    /// note's chat is on screen.
    pub(crate) fn take_sidekick_quote(&mut self) {
        if !self.sidekick_chat_shown() {
            return;
        }
        if let Some(quote) = self.shell.notes.side.quote.take() {
            self.input.text.insert_str(0, &quote);
            self.input.cursor_pos = self.input.text.len();
            self.input.input_view = None;
        }
    }
}
