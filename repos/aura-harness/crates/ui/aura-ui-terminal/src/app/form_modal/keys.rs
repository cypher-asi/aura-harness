//! Keys and pastes while a dialog is open. A key goes to the modal first
//! (`zui_kit::modal`): it moves the focus, cycles a choice, runs an
//! action, confirms or cancels. What it leaves edits the focused text
//! field as every line of the app is edited (`line_edit`).

use super::{FieldText, FormAction, FormKind, FormPlace, OpenForm};
use crate::app::line_edit::{edit_line, LineEdit};
use crate::app::line_select::{replace, selected};
use crate::app::App;
use crate::events::UiEvent;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::Instant;
use zui::event::{Key, KeyCode as ZuiKey, Modifiers};
use zui::{Component, Cx, Event};
use zui_kit::{FormPanel, FormPanelProps, Modal, ModalMessage};

/// What the app does after a key, a paste or a press on a dialog.
#[derive(Debug, Clone)]
pub(crate) enum FormOutcome {
    /// Keep it open
    Stay,
    /// Close it and send this
    Send(UiEvent),
    /// Close it and send nothing
    Close,
    /// Do this over it
    Run(FormAction),
}

/// `key` as zui takes it; `None` for a key it has no name for.
pub(super) fn zui_key(key: KeyEvent) -> Option<Event> {
    let held = key.modifiers;
    let modifiers = Modifiers {
        shift: held.contains(KeyModifiers::SHIFT) || key.code == KeyCode::BackTab,
        ctrl: held.contains(KeyModifiers::CONTROL),
        alt: held.contains(KeyModifiers::ALT),
        meta: held.contains(KeyModifiers::SUPER),
    };
    let code = match key.code {
        KeyCode::Enter => ZuiKey::Enter,
        KeyCode::Esc => ZuiKey::Escape,
        KeyCode::Tab | KeyCode::BackTab => ZuiKey::Tab,
        KeyCode::Char(' ') => ZuiKey::Space,
        KeyCode::Backspace => ZuiKey::Backspace,
        KeyCode::Delete => ZuiKey::Delete,
        KeyCode::Up => ZuiKey::Up,
        KeyCode::Down => ZuiKey::Down,
        KeyCode::Left => ZuiKey::Left,
        KeyCode::Right => ZuiKey::Right,
        KeyCode::Home => ZuiKey::Home,
        KeyCode::End => ZuiKey::End,
        KeyCode::PageUp => ZuiKey::PageUp,
        KeyCode::PageDown => ZuiKey::PageDown,
        KeyCode::Char(c) => ZuiKey::Char(c),
        _ => return None,
    };
    Some(Event::Key(Key { code, modifiers }))
}

impl OpenForm {
    /// A key: the modal's, else an edit of the focused text field.
    pub(crate) fn key(&mut self, key: KeyEvent) -> FormOutcome {
        if let Some(action) = self.enter_action(key) {
            return FormOutcome::Run(action);
        }
        match self.feed(zui_key(key)) {
            Some(message) => self.message(message),
            None => {
                self.edit(key);
                FormOutcome::Stay
            }
        }
    }

    /// Plain Enter on a field whose form has an action for it there, as
    /// the channel form's "New project".
    fn enter_action(&self, key: KeyEvent) -> Option<FormAction> {
        if key.code != KeyCode::Enter || !key.modifiers.is_empty() {
            return None;
        }
        self.kind.form().action(self.focused_field()?)
    }

    /// Feed `event` to the modal, or to the form panel for a page, at its
    /// last frame's layout.
    pub(crate) fn feed(&mut self, event: Option<Event>) -> Option<ModalMessage> {
        let event = event?;
        let theme = zui_kit::theme::theme();
        let props = super::props::bare_props(&self.kind);
        let cx = Cx::new(Instant::now(), zui::Rect::default(), &theme);
        let cx = match &self.drawn {
            Some(drawn) => cx.with_frame(&drawn.frame),
            None => cx,
        };
        match self.place {
            FormPlace::Dialog => Modal::update(&props, &mut self.modal, &event, &cx),
            FormPlace::Page => {
                let panel = FormPanelProps {
                    form: props,
                    facts: Vec::new(),
                    changed: self.kind.form().changed(),
                };
                FormPanel::update(&panel, &mut self.modal, &event, &cx)
            }
        }
    }

    /// Do what the modal said.
    pub(crate) fn message(&mut self, message: ModalMessage) -> FormOutcome {
        match message {
            ModalMessage::Confirm => self.submit(),
            ModalMessage::Cancel => FormOutcome::Close,
            ModalMessage::Focused(_) => FormOutcome::Stay,
            ModalMessage::Cycle { field, forward } => {
                self.kind.form_mut().cycle(field, forward);
                self.settle();
                FormOutcome::Stay
            }
            ModalMessage::Action(field) => self
                .kind
                .form()
                .action(field)
                .map_or(FormOutcome::Stay, FormOutcome::Run),
        }
    }

    /// The form's event, or, while it refuses, the keys on the field to
    /// fix.
    pub(crate) fn submit(&mut self) -> FormOutcome {
        match self.kind.form_mut().submit() {
            Ok(event) => FormOutcome::Send(event),
            Err(field) => {
                self.modal.attempted = true;
                self.focus(field);
                FormOutcome::Stay
            }
        }
    }

    /// An editing key on the focused text field, lowercased where the
    /// form wants it.
    fn edit(&mut self, key: KeyEvent) {
        let Some(field) = self.focused_field() else {
            return;
        };
        let key = match key.code {
            KeyCode::Char(c) if c.is_ascii_uppercase() && self.kind.form().lowercase(field) => {
                KeyEvent::new(KeyCode::Char(c.to_ascii_lowercase()), key.modifiers)
            }
            _ => key,
        };
        let form = self.kind.form_mut();
        let Some(text) = form.text_mut(field) else {
            return;
        };
        let edit = edit_line(&mut text.text, &mut text.cursor, &mut text.selection, key);
        if matches!(edit, Some(LineEdit::Changed)) {
            form.edited(field);
        }
    }

    /// Type `text` into the focused text field at its cursor, over what
    /// is selected, on one line. Nothing goes into a choice.
    pub(crate) fn paste(&mut self, text: &str) {
        let Some(field) = self.focused_field() else {
            return;
        };
        let lowercase = self.kind.form().lowercase(field);
        let form = self.kind.form_mut();
        if let Some(value) = form.text_mut(field) {
            insert(value, text, lowercase);
            form.edited(field);
        }
    }
}

impl App {
    /// A key while a dialog is open, as `zui_kit::modal` lists them.
    pub(in crate::app) fn handle_form_key(&mut self, key: KeyEvent) {
        self.end_field_drag();
        if let Some(outcome) = self.form.as_mut().map(|open| open.key(key)) {
            self.form_outcome(outcome);
        }
    }

    /// Paste `text` into the dialog's focused text field.
    pub(in crate::app) fn paste_into_form(&mut self, text: &str) {
        if let Some(open) = self.form.as_mut() {
            open.paste(text);
        }
    }

    /// Do what a key, paste or press on the dialog came to.
    pub(super) fn form_outcome(&mut self, outcome: FormOutcome) {
        let secret = matches!(
            self.form.as_ref().map(|open| &open.kind),
            Some(FormKind::Secret(_))
        );
        match outcome {
            FormOutcome::Stay => self.apply_channel_folder_choice(),
            FormOutcome::Close => self.close_form(),
            FormOutcome::Send(event) => {
                if matches!(event, UiEvent::UpdateChannel { .. }) {
                    self.keep_sent_channel_edit();
                }
                self.close_form();
                if let UiEvent::EditTodo(edit) = &event {
                    self.note_todo_edit(edit);
                }
                if self.try_send_event(event) && secret {
                    self.vault_entry_sent();
                }
            }
            FormOutcome::Run(FormAction::BrowseFolder) => self.browse_folder_for_form(),
            // Only an integration's page offers these.
            FormOutcome::Run(FormAction::Test | FormAction::Disconnect) => {}
        }
        self.ticks.redraw = true;
    }

    /// The channel form, as the session lists projects: what it offers.
    pub(in crate::app) fn projects_changed_under_form(&mut self) {
        let projects = self.project_list.every().to_vec();
        if let Some(form) = self.channel_form_mut() {
            form.set_projects(&projects);
            self.apply_channel_folder_choice();
        }
    }
}

/// Type `typed` into `value` at its cursor over its selection, without
/// line breaks, lowercased when `lowercase`.
pub(super) fn insert(value: &mut FieldText, typed: &str, lowercase: bool) {
    if let Some(range) = selected(&value.text, value.cursor, value.selection.take().as_ref()) {
        replace(&mut value.text, &mut value.cursor, range, "");
    }
    for c in typed.chars().filter(|c| !matches!(c, '\r' | '\n')) {
        let c = if lowercase { c.to_ascii_lowercase() } else { c };
        let at = value.cursor.min(value.text.len());
        if !value.text.is_char_boundary(at) {
            return;
        }
        value.text.insert(at, c);
        value.cursor = at + c.len_utf8();
    }
}
