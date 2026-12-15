//! A modal's fields: what each holds, how it takes input, and what is
//! wrong with it once a confirm was tried.

use super::style::{ACTION, CHOICE, SECRET, TEXT};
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
            Self::Text => TEXT,
            Self::Secret => SECRET,
            Self::Choice => CHOICE,
            Self::Action => ACTION,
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
