//! A modal form: a dialog that makes or changes something. It has a
//! title, field rows, an error line under a field that needs fixing, and
//! Cancel and Confirm buttons. Every create or edit dialog of an app goes
//! through it, so they all look and behave the same.
//!
//! - **Keys.** Escape cancels. Ctrl+Enter (or Meta+Enter) confirms from
//!   anywhere. Enter goes to the next field, and confirms on the last
//!   one or on Confirm; on Cancel it cancels, and on an action row it
//!   runs the action. Tab and Down go to the next of the fields, Cancel
//!   and Confirm, Shift+Tab and Up to the one before, wrapping and
//!   skipping disabled fields. Left and Right (or Space) cycle a choice,
//!   and move between the buttons.
//! - **Pointer.** A press on a field focuses it (and runs an action
//!   row); a click on a button cancels or confirms.
//! - **Validation.** A confirm while a required field is empty, or any
//!   field has an error, sends nothing: the modal focuses the first such
//!   field and shows `Required` or its error under it.
//!
//! The text of a field belongs to its owner, which edits it with the
//! keys the modal leaves ([`Modal::update`] returns `None` for them) and
//! hands it back in [`ModalField::value`] for the view. Its look comes
//! from the `modal` rules.

mod keys;
mod style;
mod view;

#[cfg(test)]
mod tests;

pub use style::rules;
/// A field's row, for [`crate::kit::FormPanel`], which lays the modal's
/// fields out in a panel.
pub(crate) use view::field_row;

use crate::behavior::Interaction;
use crate::{Component, Cx, Event, Key, Node, ViewCx};

use crate::kit::TextInputState;

/// What a field "Required" says under it once a confirm was tried.
pub const REQUIRED: &str = "Required";

/// What a field holds and how it takes input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FieldKind {
    /// One line of text
    #[default]
    Text,
    /// One line of text shown as dots
    Secret,
    /// One of several values, cycled with Left and Right
    Choice,
    /// A row that does something when chosen, such as opening a browser
    Action,
}

impl FieldKind {
    /// The variant its field is styled by.
    #[must_use]
    pub const fn variant(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Secret => "secret",
            Self::Choice => "choice",
            Self::Action => "action",
        }
    }

    /// Whether it holds text the owner edits.
    #[must_use]
    pub const fn is_text(self) -> bool {
        matches!(self, Self::Text | Self::Secret)
    }
}

/// One row of a modal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModalField {
    /// What the row is called, such as `Name`
    pub label: String,
    pub kind: FieldKind,
    /// A text field's text and caret; a choice's value in `text`
    pub value: TextInputState,
    /// What an empty text field shows
    pub placeholder: String,
    /// A muted line under the value, such as a project's folder
    pub detail: Option<String>,
    /// What is wrong with the value; shown, and blocks a confirm
    pub error: Option<String>,
    /// Whether an empty text blocks a confirm
    pub required: bool,
    /// Whether it takes no focus and no input
    pub disabled: bool,
}

impl ModalField {
    /// A text field called `label`.
    #[must_use]
    pub fn text(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ..Self::default()
        }
    }

    /// A secret field called `label`, its text shown as dots.
    #[must_use]
    pub fn secret(label: impl Into<String>) -> Self {
        Self {
            kind: FieldKind::Secret,
            ..Self::text(label)
        }
    }

    /// A choice called `label` showing `value`.
    #[must_use]
    pub fn choice(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            kind: FieldKind::Choice,
            value: TextInputState::with_text(value),
            ..Self::text(label)
        }
    }

    /// An action row reading `label`.
    #[must_use]
    pub fn action(label: impl Into<String>) -> Self {
        Self {
            kind: FieldKind::Action,
            ..Self::text(label)
        }
    }

    /// `self` holding `value`.
    #[must_use]
    pub fn value(self, value: TextInputState) -> Self {
        Self { value, ..self }
    }

    /// `self` showing `placeholder` while empty.
    #[must_use]
    pub fn placeholder(self, placeholder: impl Into<String>) -> Self {
        Self {
            placeholder: placeholder.into(),
            ..self
        }
    }

    /// `self` with the muted line `detail` under it.
    #[must_use]
    pub fn detail(self, detail: Option<String>) -> Self {
        Self { detail, ..self }
    }

    /// `self` with the error `error`.
    #[must_use]
    pub fn error(self, error: Option<String>) -> Self {
        Self { error, ..self }
    }

    /// `self`, which must not be left empty.
    #[must_use]
    pub fn required(self) -> Self {
        Self {
            required: true,
            ..self
        }
    }

    /// `self` disabled when `disabled`.
    #[must_use]
    pub fn disabled(self, disabled: bool) -> Self {
        Self { disabled, ..self }
    }

    /// What is wrong with it, once a confirm was `attempted`: its error,
    /// else [`REQUIRED`] for a required text left empty.
    #[must_use]
    pub fn problem(&self, attempted: bool) -> Option<&str> {
        if self.disabled {
            return None;
        }
        if let Some(error) = &self.error {
            return Some(error);
        }
        let empty = self.kind.is_text() && self.value.text.trim().is_empty();
        (attempted && self.required && empty).then_some(REQUIRED)
    }
}

/// What a modal shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModalProps {
    /// Its key; its parts are keyed under it
    pub key: Key,
    /// Its title, such as `New channel`
    pub title: String,
    /// Its rows, top to bottom
    pub fields: Vec<ModalField>,
    /// The confirm button's words, such as `Create`
    pub confirm: String,
    /// The cancel button's words
    pub cancel: String,
    /// A line over the buttons, such as what just went wrong
    pub status: Option<String>,
}

impl ModalProps {
    /// A modal keyed `key` titled `title` of `fields`, confirmed by
    /// `confirm` and cancelled by `Cancel`.
    #[must_use]
    pub fn new(
        key: impl Into<Key>,
        title: impl Into<String>,
        fields: Vec<ModalField>,
        confirm: impl Into<String>,
    ) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            fields,
            confirm: confirm.into(),
            cancel: "Cancel".to_string(),
            status: None,
        }
    }

    /// The key of field `index`'s row.
    #[must_use]
    pub fn field_key(&self, index: usize) -> Key {
        self.key.child(index)
    }

    /// The key of field `index`'s value, where its text is laid out.
    #[must_use]
    pub fn value_key(&self, index: usize) -> Key {
        self.field_key(index).child("value")
    }

    /// The key of the first run of field `index`'s value: its text starts
    /// at its left.
    #[must_use]
    pub fn text_key(&self, index: usize) -> Key {
        self.value_key(index).child(0)
    }

    /// The key of the body: the rows, the status and the buttons.
    #[must_use]
    pub fn body_key(&self) -> Key {
        self.key.child("body")
    }

    /// The key of the row of buttons.
    #[must_use]
    pub fn buttons_key(&self) -> Key {
        self.key.child("buttons")
    }

    /// The key of the cancel button.
    #[must_use]
    pub fn cancel_key(&self) -> Key {
        self.key.child("cancel")
    }

    /// The key of the confirm button.
    #[must_use]
    pub fn confirm_key(&self) -> Key {
        self.key.child("confirm")
    }

    /// Whether field `index` exists and takes focus.
    #[must_use]
    pub fn focusable(&self, index: usize) -> bool {
        self.fields.get(index).is_some_and(|field| !field.disabled)
    }

    /// The first field that blocks a confirm, if any.
    #[must_use]
    pub fn first_problem(&self) -> Option<usize> {
        self.fields
            .iter()
            .position(|field| field.problem(true).is_some())
    }
}

/// What has the keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalFocus {
    /// A field, by index
    Field(usize),
    /// The cancel button
    Cancel,
    /// The confirm button
    Confirm,
}

impl Default for ModalFocus {
    fn default() -> Self {
        Self::Field(0)
    }
}

/// What a modal remembers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModalState {
    /// What has the keys
    pub focus: ModalFocus,
    /// Whether a confirm was tried, so empty required fields say so
    pub attempted: bool,
    /// The cancel button's hover, press and focus
    pub cancel: Interaction,
    /// The confirm button's hover, press and focus
    pub confirm: Interaction,
}

impl ModalState {
    /// Give the keys to `focus`.
    pub fn focus(&mut self, focus: ModalFocus) {
        self.focus = focus;
        let nowhere = crate::Rect::default();
        self.cancel
            .handle(&Event::Focus(focus == ModalFocus::Cancel), nowhere);
        self.confirm
            .handle(&Event::Focus(focus == ModalFocus::Confirm), nowhere);
    }

    /// Move a focus on a field that is gone or disabled to the next field
    /// that takes it, or to Cancel when none does.
    pub fn settle(&mut self, props: &ModalProps) {
        let ModalFocus::Field(index) = self.focus else {
            return;
        };
        if props.focusable(index) {
            return;
        }
        let next = (index..props.fields.len())
            .chain(0..index)
            .find(|&i| props.focusable(i));
        self.focus(next.map_or(ModalFocus::Cancel, ModalFocus::Field));
    }

    /// The field with the keys, if a field has them.
    #[must_use]
    pub const fn field(&self) -> Option<usize> {
        match self.focus {
            ModalFocus::Field(index) => Some(index),
            _ => None,
        }
    }
}

/// What a modal tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalMessage {
    /// Every field is good: make or change the thing
    Confirm,
    /// Close it and do nothing
    Cancel,
    /// The keys went to this, by a key, a press or a refused confirm
    Focused(ModalFocus),
    /// Choice `field` goes to its next value (`forward`) or the one before
    Cycle { field: usize, forward: bool },
    /// Action row `field` was chosen
    Action(usize),
}

/// The modal component.
pub struct Modal;

impl Modal {
    /// The modal's body without its card and title: the rows, the status
    /// and the buttons, for a host that draws the frame and title itself.
    #[must_use]
    pub fn body(props: &ModalProps, state: &ModalState, cx: &ViewCx<'_>) -> Node {
        view::body(props, state, cx)
    }
}

impl Component for Modal {
    type Props = ModalProps;
    type State = ModalState;
    type Message = ModalMessage;

    /// Keys move the focus, cycle choices, confirm and cancel; pointer
    /// events press fields and buttons at their bounds in `cx.frame`. Any
    /// other key or text is the owner's, for the focused text field.
    fn update(
        props: &ModalProps,
        state: &mut ModalState,
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<ModalMessage> {
        state.settle(props);
        match event {
            Event::Key(key) => keys::on_key(props, state, *key),
            Event::PointerMove(_)
            | Event::PointerDown { .. }
            | Event::PointerUp { .. }
            | Event::PointerLeave => keys::on_pointer(props, state, event, cx),
            _ => None,
        }
    }

    fn view(props: &ModalProps, state: &ModalState, cx: &ViewCx<'_>) -> Node {
        view::view(props, state, cx)
    }
}
