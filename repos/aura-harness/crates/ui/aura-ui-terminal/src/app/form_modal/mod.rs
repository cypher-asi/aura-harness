//! The one host of every dialog that makes or changes something: the
//! search rows' `+` (a channel, a project, a permanent agent, a workflow,
//! a vault secret) and the channel menu's "Edit channel". Each is a
//! [`CreateForm`] shown through zui's kit [`zui::kit::Modal`], so they all
//! look and behave alike: the keys, the focus order, the buttons and the
//! checks are the modal's (`zui::kit::modal`).
//!
//! The text of a field is the form's, a [`FieldText`] edited as every
//! line of the app is (`line_edit`), so the pointer's selection and the
//! text menu work on it through [`crate::app::FieldId::Form`]. The modal
//! is told each text only to draw it (`props`).
//!
//! - `keys`: a key goes to the modal first; what it leaves edits the
//!   focused text field.
//! - `pointer`: a press on a field's text selects in it; any other is the
//!   modal's, at the bounds it was laid out at last frame.
//! - `props`: the modal's props for a body of a given width, each text
//!   shown from where it started last frame.
//!
//! The same host runs a form edited in place in a panel ([`FormPlace::Page`],
//! zui's kit `FormPanel`): an integration's page
//! (`apps::integrations::page`), whose text fields are
//! [`crate::app::FieldId::Page`].

mod keys;
mod named;
mod pointer;
mod project;
mod props;
mod repository;
mod secret;
pub(crate) use repository::RepositoryForm;
#[cfg(test)]
mod tests;
mod todo;

pub(crate) use keys::FormOutcome;
#[cfg(test)]
pub(crate) use named::AGENT_NAME_HINT;
pub(crate) use named::{NameForm, NameTarget};
pub(crate) use project::ProjectForm;
#[cfg(test)]
pub(crate) use project::NOT_A_FOLDER;
pub(crate) use props::FormView;
pub(crate) use secret::SecretForm;
pub(crate) use todo::TodoForm;

use super::apps::integrations::IntegrationForm;
use super::channel_form::ChannelForm;
use super::line_select::drag::LineParts;
use super::line_select::LineSelection;
use super::{App, Dialog};
use crate::events::UiEvent;
use std::path::PathBuf;
use zui::kit::{Fact, FieldKind, ModalField, ModalFocus, ModalState};

/// The key the modal and its parts are laid out under.
pub(crate) const FORM_KEY: &str = "form";

/// A field's text, its cursor (a byte offset on a char boundary) and
/// what of it is selected.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FieldText {
    pub(crate) text: String,
    pub(crate) cursor: usize,
    pub(crate) selection: Option<LineSelection>,
}

impl FieldText {
    /// `text` with the cursor at its end.
    pub(crate) fn at_end(text: &str) -> Self {
        Self {
            text: text.to_string(),
            cursor: text.len(),
            selection: None,
        }
    }

    /// Its text, cursor and selection, to edit them.
    pub(crate) fn parts(&mut self) -> LineParts<'_> {
        LineParts {
            text: &mut self.text,
            cursor: &mut self.cursor,
            selection: &mut self.selection,
        }
    }
}

/// What a form asks the app to do besides editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormAction {
    /// Open the folder browser over the form; the folder picked goes to
    /// [`CreateForm::folder_picked`]
    BrowseFolder,
    /// Run an integration's health check, from its page
    Test,
    /// Remove an integration's stored key, from its page
    Disconnect,
}

/// Where a form is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum FormPlace {
    /// In a dialog over the screen (zui's kit `Modal`)
    #[default]
    Dialog,
    /// In place, in a panel (zui's kit `FormPanel`): its buttons work
    /// only once [`CreateForm::changed`]
    Page,
}

/// A dialog's fields and what it sends: what each form of [`FormKind`]
/// gives the host.
pub(crate) trait CreateForm {
    /// The frame's title, in capitals as panels are titled.
    fn title(&self) -> String;

    /// The confirm button's words.
    fn confirm_label(&self) -> &'static str {
        "Create"
    }

    /// The rows, top to bottom. A text field's value is left empty: the
    /// host shows [`Self::text`] in it.
    fn fields(&self) -> Vec<ModalField>;

    /// Field `field`'s text, for a text field.
    fn text(&self, field: usize) -> Option<&FieldText>;

    /// Field `field`'s text, to edit it.
    fn text_mut(&mut self, field: usize) -> Option<&mut FieldText>;

    /// Whether letters typed into `field` are lowercased.
    fn lowercase(&self, _field: usize) -> bool {
        false
    }

    /// Choice `field` goes to its next value, or the one before.
    fn cycle(&mut self, _field: usize, _forward: bool) {}

    /// What Enter (or a press) on `field` does instead of moving on.
    fn action(&self, _field: usize) -> Option<FormAction> {
        None
    }

    /// Field `field`'s text changed.
    fn edited(&mut self, _field: usize) {}

    /// The folder browser it opened picked `folder`: an event to send.
    fn folder_picked(&mut self, _folder: PathBuf) -> Option<UiEvent> {
        None
    }

    /// Whether anything differs from what is stored: a page's Cancel and
    /// Save work only then. A dialog's always do.
    fn changed(&self) -> bool {
        true
    }

    /// The line over the buttons: what the last save said, or that one
    /// is on its way.
    fn status(&self) -> Option<String> {
        None
    }

    /// Read-only rows a page shows above the fields.
    fn facts(&self) -> Vec<Fact> {
        Vec::new()
    }

    /// Whether field `field` holds a secret, shown as dots: its text is
    /// never copied or cut.
    fn is_secret(&self, field: usize) -> bool {
        self.fields()
            .get(field)
            .is_some_and(|row| row.kind == FieldKind::Secret)
    }

    /// The event to send, or the field to fix first.
    ///
    /// # Errors
    /// The index of a field the form refuses as it is.
    fn submit(&mut self) -> Result<UiEvent, usize>;
}

/// The forms the host shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FormKind {
    /// A new channel, or one being changed
    Channel(Box<ChannelForm>),
    /// A new project, by its folder
    Project(ProjectForm),
    /// A new permanent agent or workflow, by its name
    Name(NameForm),
    /// Edit a channel project repository
    Repository(RepositoryForm),
    /// A new vault secret
    Secret(SecretForm),
    /// A new text for an item of an agent's to-do list
    Todo(TodoForm),
    /// An integration's details, on its page
    Integration(Box<IntegrationForm>),
}

impl FormKind {
    /// The form, to read.
    pub(crate) fn form(&self) -> &dyn CreateForm {
        match self {
            Self::Channel(form) => form.as_ref(),
            Self::Project(form) => form,
            Self::Name(form) => form,
            Self::Repository(form) => form,
            Self::Secret(form) => form,
            Self::Todo(form) => form,
            Self::Integration(form) => form.as_ref(),
        }
    }

    /// The form, to change.
    pub(crate) fn form_mut(&mut self) -> &mut dyn CreateForm {
        match self {
            Self::Channel(form) => form.as_mut(),
            Self::Project(form) => form,
            Self::Name(form) => form,
            Self::Repository(form) => form,
            Self::Secret(form) => form,
            Self::Todo(form) => form,
            Self::Integration(form) => form.as_mut(),
        }
    }
}

/// The body as laid out last frame, for the pointer.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DrawnForm {
    /// The zui frame of the body, laid out from (0, 0)
    pub(crate) frame: zui::Frame,
    /// The screen cell of the body's top-left
    pub(crate) origin: (u16, u16),
}

/// The open dialog: its form and the modal's state.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OpenForm {
    pub(crate) kind: FormKind,
    pub(crate) place: FormPlace,
    pub(crate) modal: ModalState,
    pub(crate) drawn: Option<DrawnForm>,
}

impl OpenForm {
    /// `kind` on its first field that takes focus.
    pub(crate) fn new(kind: FormKind) -> Self {
        let mut open = Self {
            kind,
            place: FormPlace::Dialog,
            modal: ModalState::default(),
            drawn: None,
        };
        open.settle();
        open
    }

    /// `kind` shown in place in a panel, on its first field that takes
    /// focus.
    pub(crate) fn page(kind: FormKind) -> Self {
        Self {
            place: FormPlace::Page,
            ..Self::new(kind)
        }
    }

    /// Move a focus on a field that no longer takes it to one that does.
    fn settle(&mut self) {
        let props = zui::kit::ModalProps::new(FORM_KEY, "", self.kind.form().fields(), "");
        self.modal.settle(&props);
    }

    /// The field with the keys, if a field has them.
    pub(crate) const fn focused_field(&self) -> Option<usize> {
        self.modal.field()
    }

    /// Give the keys to `field`.
    pub(crate) fn focus(&mut self, field: usize) {
        self.modal.focus(ModalFocus::Field(field));
        self.settle();
    }
}

impl App {
    /// The dialog open, while one is.
    #[must_use]
    pub(crate) const fn open_form(&self) -> Option<&OpenForm> {
        self.form.as_ref()
    }

    /// The channel form, while it is the one open.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn channel_form(&self) -> Option<&ChannelForm> {
        match &self.form.as_ref()?.kind {
            FormKind::Channel(form) => Some(form.as_ref()),
            _ => None,
        }
    }

    /// The channel form, to change, while it is the one open.
    pub(crate) fn channel_form_mut(&mut self) -> Option<&mut ChannelForm> {
        match &mut self.form.as_mut()?.kind {
            FormKind::Channel(form) => Some(form.as_mut()),
            _ => None,
        }
    }

    /// What has the keys in the open dialog.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn form_focus(&self) -> Option<ModalFocus> {
        self.form.as_ref().map(|open| open.modal.focus)
    }

    /// Open `kind` over the screen, in place of any dialog open.
    pub(crate) fn open_form_dialog(&mut self, kind: FormKind) {
        self.open_dialog(Dialog::Form);
        self.form = Some(OpenForm::new(kind));
    }

    /// Close the dialog and send nothing.
    pub(crate) fn close_form(&mut self) {
        self.end_field_drag();
        self.close_dialog();
    }

    /// Field `field`'s text, cursor and selection, while it is shown.
    pub(crate) fn form_line_parts(&mut self, field: usize) -> Option<LineParts<'_>> {
        let open = self.form.as_mut()?;
        Some(open.kind.form_mut().text_mut(field)?.parts())
    }

    /// The text of field `field` changed under the pointer or the menu.
    pub(crate) fn form_field_edited(&mut self, field: usize) {
        if let Some(open) = self.form.as_mut() {
            open.kind.form_mut().edited(field);
        }
    }

    /// Give the keys to field `field` of the dialog.
    pub(crate) fn focus_form_field(&mut self, field: usize) {
        if let Some(open) = self.form.as_mut() {
            open.focus(field);
        }
    }

    /// The text field the keys go to in the dialog, if one does.
    pub(crate) fn focused_form_field(&self) -> Option<usize> {
        let open = self.form.as_ref()?;
        let field = open.focused_field()?;
        open.kind.form().text(field).map(|_| field)
    }

    /// The folder browser the dialog opened picked `folder`: the dialog
    /// comes back with it.
    pub(in crate::app) fn return_to_form_with_folder(&mut self, folder: PathBuf) {
        self.open_dialog(Dialog::Form);
        let event = self
            .form
            .as_mut()
            .and_then(|open| open.kind.form_mut().folder_picked(folder));
        if let Some(event) = event {
            self.try_send_event(event);
        }
        self.apply_channel_folder_choice();
    }

    /// The folder browser the dialog opened was closed with no folder:
    /// the dialog comes back as it was.
    pub(in crate::app) fn return_to_form(&mut self) {
        self.open_dialog(Dialog::Form);
    }
}
