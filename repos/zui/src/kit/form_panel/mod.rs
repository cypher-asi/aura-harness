//! A form panel: the details of one thing, edited in place inside a panel
//! rather than in a dialog over the screen. It has read-only fact rows
//! on top, then the [`crate::kit::Modal`]'s field rows, an error line under a
//! field that needs fixing, a status line and Cancel and Save buttons.
//! A page that edits what is picked in a list beside it (an integration,
//! a setting with text) goes through it, so it behaves as the modal
//! does.
//!
//! - **Keys and pointer.** The modal's ([`crate::kit::modal`]): Tab, Up and
//!   Down move, Left and Right cycle a choice, Enter goes on or saves,
//!   Ctrl+Enter saves, Escape cancels.
//! - **Changed.** Cancel and Save work only once something changed
//!   ([`FormPanelProps::changed`]): until then they are drawn disabled,
//!   take no pointer and a confirm sends nothing. Escape still says
//!   [`ModalMessage::Cancel`], for an owner that closes the panel then.
//! - **Validation.** The modal's: a confirm while a field has a problem
//!   focuses it and shows the problem under it.
//!
//! Its look comes from the `form-panel` rules and the modal's.

mod style;
mod view;

#[cfg(test)]
mod tests;

pub use style::{rules, CLASS, ERROR, FACT, FACT_LABEL, FACT_VALUE, MUTED, PLAIN, SUCCESS};

use crate::event::KeyCode;
use crate::kit::{Modal, ModalMessage, ModalProps, ModalState};
use crate::{Component, Cx, Event, Key, Node, ViewCx};

/// How a fact's value reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FactTone {
    /// In the body colour
    #[default]
    Plain,
    /// Muted: a value that matters less
    Muted,
    /// In the success colour: connected, on
    Success,
    /// In the error colour: failed
    Error,
}

impl FactTone {
    /// The variant its value is styled by.
    #[must_use]
    pub const fn variant(self) -> &'static str {
        match self {
            Self::Plain => PLAIN,
            Self::Muted => MUTED,
            Self::Success => SUCCESS,
            Self::Error => ERROR,
        }
    }
}

/// A read-only row: what it is called and what it says.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Fact {
    pub label: String,
    pub value: String,
    pub tone: FactTone,
}

impl Fact {
    /// A plain fact.
    #[must_use]
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            tone: FactTone::Plain,
        }
    }

    /// `self` read in `tone`.
    #[must_use]
    pub fn tone(self, tone: FactTone) -> Self {
        Self { tone, ..self }
    }
}

/// What a form panel shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FormPanelProps {
    /// The fields, keyed as the modal keys them, the confirm button's
    /// words (`Save`), the cancel button's and the status line. Its title
    /// is the host's: a panel's header names what is edited.
    pub form: ModalProps,
    /// Read-only rows above the fields
    pub facts: Vec<Fact>,
    /// Whether anything differs from what is stored: Cancel and Save
    /// work only then
    pub changed: bool,
}

impl FormPanelProps {
    /// The key of fact `index`'s row.
    #[must_use]
    pub fn fact_key(&self, index: usize) -> Key {
        self.form.key.child("fact").child(index)
    }
}

/// The form panel component. Its state and messages are the modal's.
pub struct FormPanel;

impl Component for FormPanel {
    type Props = FormPanelProps;
    type State = ModalState;
    type Message = ModalMessage;

    /// The modal's update, with the buttons disabled and a confirm, or a
    /// cancel but by Escape, dropped while nothing changed.
    fn update(
        props: &FormPanelProps,
        state: &mut ModalState,
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<ModalMessage> {
        let unchanged = !props.changed;
        state.cancel.set_disabled(unchanged);
        state.confirm.set_disabled(unchanged);
        let attempted = state.attempted;
        let message = Modal::update(&props.form, state, event, cx);
        if !unchanged {
            return message;
        }
        // Nothing to save, so nothing to complain about either.
        state.attempted = attempted;
        match message {
            Some(ModalMessage::Confirm) => None,
            Some(ModalMessage::Cancel) if !is_escape(event) => None,
            other => other,
        }
    }

    fn view(props: &FormPanelProps, state: &ModalState, cx: &ViewCx<'_>) -> Node {
        view::view(props, state, cx)
    }
}

/// Whether `event` is the Escape key.
fn is_escape(event: &Event) -> bool {
    matches!(event, Event::Key(key) if key.code == KeyCode::Escape)
}
