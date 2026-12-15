//! The note in the main panel: a `zui::kit::TextArea` holding its text,
//! with textcat's Markdown commands before its own keys. Every edit the
//! user makes goes to the session as `NotesRequest::Edited`; changes the
//! session makes come in through [`OpenNote::changed`] as one step.
//!
//! - Enter continues a list or quote; a paste into a numbered list
//!   follows its numbers.
//! - Ctrl+B, Ctrl+I, Ctrl+U and Ctrl+E wrap the selection in `**`, `*`,
//!   `<u>` and `` ` ``; Ctrl+Shift+M switches live preview and source.
//! - A click on a task's box ticks it.
//! - In a conflict, `K` keeps yours and `T` takes the file's.

use super::{preview, App, OpenNote};
use aura_core_notes::commands::{enter, paste, toggle_task, toggle_wrap, Wrap};
use aura_core_notes::settings::MarkdownMode;
use aura_core_notes::{Selection, TextChange, TextEdit};
use aura_ui::events::NotesRequest;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
use ratatui::layout::Rect;
use std::time::Instant;
use zui::event::{Button, Key as ZuiKey, KeyCode as Code, Modifiers};
use zui::geom::{Point, Rect as ZuiRect};
use zui::kit::{Decorations, Edit, Origin, TextArea, TextAreaMessage, TextAreaProps, Transaction};
use zui::{Component, Cx, Event};

impl OpenNote {
    /// The note's text as the editor holds it.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn text(&self) -> &str {
        self.editor.text()
    }

    /// The editor's props, `area` big.
    pub(crate) fn props(&self, area: Rect) -> TextAreaProps {
        let mut props = TextAreaProps::new(
            "note-editor",
            usize::from(area.width),
            usize::from(area.height),
        );
        props.read_only = self.view.meta.read_only || self.conflict.is_some();
        props.decorations = self.decorations.clone();
        props.char_width = |c| unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
        props
    }

    /// Lay Markdown over the text again.
    pub(crate) fn decorate(&mut self, mode: MarkdownMode) {
        self.decorations =
            preview::decorations(self.editor.text(), mode == MarkdownMode::LivePreview);
    }

    /// The session changed the text by `edits`.
    pub(crate) fn changed(&mut self, edits: &[TextEdit], mode: MarkdownMode) {
        let tx = Transaction {
            edits: edits.iter().map(to_edit).collect(),
            anchor: 0,
            head: 0,
        };
        self.editor.apply(&tx, Origin::Remote);
        self.decorate(mode);
    }
}

fn to_edit(edit: &TextEdit) -> Edit {
    Edit {
        range: edit.range.clone(),
        insert: edit.insert.clone(),
    }
}

fn to_text_edit(edit: &Edit) -> TextEdit {
    TextEdit::replace(edit.range.clone(), edit.insert.clone())
}

fn transaction(change: &TextChange) -> Transaction {
    Transaction {
        edits: change.edits.iter().map(to_edit).collect(),
        anchor: change.selection.anchor,
        head: change.selection.head,
    }
}

impl App {
    /// A key while the note has the keys.
    pub(crate) fn note_editor_key(&mut self, key: KeyEvent) {
        if self.conflict_key(key.code) || self.markdown_key(key) {
            return;
        }
        if let Some(event) = zui_event(key) {
            self.feed_editor(&event);
        }
    }

    /// `K` or `T` in a conflict.
    fn conflict_key(&mut self, code: KeyCode) -> bool {
        let keep_mine = match code {
            KeyCode::Char('K') => true,
            KeyCode::Char('T') => false,
            _ => return false,
        };
        let conflicted = self
            .shell
            .notes
            .note
            .as_ref()
            .filter(|open| open.conflict.is_some());
        let Some(note) = conflicted.map(|open| open.view.note.clone()) else {
            return false;
        };
        self.notes_request(NotesRequest::Resolve { note, keep_mine });
        true
    }

    /// textcat's Markdown keys; whether `key` was one.
    fn markdown_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let wrap = match key.code {
            KeyCode::Char('b') if ctrl => Some(Wrap::Bold),
            KeyCode::Char('i') if ctrl => Some(Wrap::Italic),
            KeyCode::Char('u') if ctrl => Some(Wrap::Underline),
            KeyCode::Char('e') if ctrl => Some(Wrap::Code),
            _ => None,
        };
        if let Some(wrap) = wrap {
            self.command(|text, selection| Some(toggle_wrap(text, selection, wrap)));
            return true;
        }
        match key.code {
            KeyCode::Char('m' | 'M') if ctrl && key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.toggle_markdown_mode();
                true
            }
            KeyCode::Enter if key.modifiers.is_empty() => {
                self.command(|text, selection| Some(enter(text, selection)));
                true
            }
            _ => false,
        }
    }

    /// Run a Markdown command on the note's text and selection.
    pub(super) fn command(&mut self, run: impl FnOnce(&str, Selection) -> Option<TextChange>) {
        let Some(open) = self
            .shell
            .notes
            .note
            .as_mut()
            .filter(|open| !open.view.meta.read_only)
        else {
            return;
        };
        let range = open.editor.selection();
        let caret = open.editor.caret();
        let anchor = if caret == range.start {
            range.end
        } else {
            range.start
        };
        let Some(change) = run(open.editor.text(), Selection::new(anchor, caret)) else {
            return;
        };
        let tx = transaction(&change);
        if open.editor.apply(&tx, Origin::Command) {
            let area = self.shell.notes.editor_area.unwrap_or_default();
            if let Some(open) = self.shell.notes.note.as_mut() {
                // The area scrolls itself for its own keys, not for these.
                open.editor.scroll_to_caret(&open.props(area));
            }
            self.note_edited(&tx);
        }
    }

    fn toggle_markdown_mode(&mut self) {
        let notes = &mut self.shell.notes;
        let editor = &mut notes.settings.editor;
        editor.markdown_mode = match editor.markdown_mode {
            MarkdownMode::LivePreview => MarkdownMode::Source,
            MarkdownMode::Source => MarkdownMode::LivePreview,
        };
        let mode = editor.markdown_mode;
        if let Some(open) = notes.note.as_mut() {
            open.decorate(mode);
        }
        let settings = notes.settings.clone();
        self.notes_request(NotesRequest::SetSettings(settings));
    }

    /// Paste `text` into the note when it has the keys; whether it did.
    pub(crate) fn paste_into_note(&mut self, text: &str) -> bool {
        let editing = self.shell_app() == crate::app::shell::ShellApp::Notes
            && self.shell.notes.focus == super::NotesFocus::Editor;
        if editing {
            self.command(|note, selection| Some(paste(note, selection, text)));
        }
        editing
    }

    /// Hand `event` to the editor, then act on what it says.
    pub(crate) fn feed_editor(&mut self, event: &Event) {
        let area = self.shell.notes.editor_area.unwrap_or_default();
        let theme = zui::Theme::default();
        let bounds = ZuiRect::new(0.0, 0.0, f32::from(area.width), f32::from(area.height));
        let Some(open) = self.shell.notes.note.as_mut() else {
            return;
        };
        let props = open.props(area);
        let cx = Cx::new(Instant::now(), bounds, &theme);
        let message = TextArea::update(&props, &mut open.editor, event, &cx);
        match message {
            Some(TextAreaMessage::Edited(tx)) => self.note_edited(&tx),
            Some(TextAreaMessage::WidgetClicked(id)) => self.widget_clicked(id),
            _ => {}
        }
        self.request_redraw();
    }

    /// The user changed the note by `tx` (already in the editor).
    fn note_edited(&mut self, tx: &Transaction) {
        let mode = self.shell.notes.settings.editor.markdown_mode;
        let Some(open) = self.shell.notes.note.as_mut() else {
            return;
        };
        open.saved = false;
        open.decorate(mode);
        let note = open.view.note.clone();
        let edits = tx.edits.iter().map(to_text_edit).collect();
        self.notes_request(NotesRequest::Edited { note, edits });
    }

    /// A click on hidden range `id`'s widget: a task's box ticks.
    fn widget_clicked(&mut self, id: u32) {
        let at = self.shell.notes.note.as_ref().and_then(|open| {
            let index = usize::try_from(id).ok()?;
            open.decorations
                .hidden
                .get(index)
                .map(|hidden| hidden.range.start)
        });
        if let Some(at) = at {
            self.command(|text, selection| toggle_task(text, at, selection));
        }
    }

    /// The pointer over the note: whether it was there.
    pub(crate) fn note_mouse(&mut self, kind: MouseEventKind, column: u16, row: u16) -> bool {
        // The selection toolbar floats over the note and takes its cells.
        if let Some(action) = self.shell.notes.toolbar_at(column, row) {
            if kind == MouseEventKind::Down(MouseButton::Left) {
                self.run_toolbar(action);
            }
            return true;
        }
        let Some(area) = self.shell.notes.editor_area.filter(|area| {
            self.shell.notes.note.is_some() && crate::app::contains(Some(*area), column, row)
        }) else {
            return false;
        };
        let at = Point::new(
            f32::from(column - area.x) + 0.5,
            f32::from(row - area.y) + 0.5,
        );
        let event = match kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.shell.notes.focus = super::NotesFocus::Editor;
                if let Some(open) = self.shell.notes.note.as_mut() {
                    open.editor
                        .interaction
                        .handle(&Event::Focus(true), ZuiRect::default());
                }
                Event::PointerDown {
                    at,
                    button: Button::Primary,
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => Event::PointerMove(at),
            MouseEventKind::Up(MouseButton::Left) => Event::PointerUp {
                at,
                button: Button::Primary,
            },
            MouseEventKind::ScrollDown => Event::Wheel {
                at,
                delta: Point::new(0.0, 3.0),
            },
            MouseEventKind::ScrollUp => Event::Wheel {
                at,
                delta: Point::new(0.0, -3.0),
            },
            _ => return true,
        };
        self.feed_editor(&event);
        true
    }
}

/// `key` as the editor takes it: typed text, or a key.
fn zui_event(key: KeyEvent) -> Option<Event> {
    let modifiers = Modifiers {
        shift: key.modifiers.contains(KeyModifiers::SHIFT),
        ctrl: key.modifiers.contains(KeyModifiers::CONTROL),
        alt: key.modifiers.contains(KeyModifiers::ALT),
        meta: key.modifiers.contains(KeyModifiers::SUPER),
    };
    let code = match key.code {
        KeyCode::Char(c) if !modifiers.ctrl && !modifiers.alt => {
            return Some(Event::Text(c.to_string()))
        }
        KeyCode::Char(c) => Code::Char(c),
        KeyCode::Enter => Code::Enter,
        KeyCode::Tab => Code::Tab,
        KeyCode::Backspace => Code::Backspace,
        KeyCode::Delete => Code::Delete,
        KeyCode::Up => Code::Up,
        KeyCode::Down => Code::Down,
        KeyCode::Left => Code::Left,
        KeyCode::Right => Code::Right,
        KeyCode::Home => Code::Home,
        KeyCode::End => Code::End,
        KeyCode::PageUp => Code::PageUp,
        KeyCode::PageDown => Code::PageDown,
        _ => return None,
    };
    Some(Event::Key(ZuiKey { code, modifiers }))
}

/// Decorations for a note just opened.
pub(crate) fn opened_decorations(text: &str, mode: MarkdownMode) -> Decorations {
    preview::decorations(text, mode == MarkdownMode::LivePreview)
}
