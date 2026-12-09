//! A button: a label, an icon or both, clicked with the pointer or
//! activated with Enter or Space while focused. Its sizes, colours and
//! states come from the `button` rules; [`crate::kit::IconButton`] and
//! [`crate::kit::CopyButton`] specialise it.

mod style;
mod view;

#[cfg(test)]
mod tests;

pub use style::{rules, CLASS, DIALOG, ICON, ICON_ONLY, LABEL, LARGE, PRIMARY, SMALL};

use crate::behavior::Interaction;
use crate::{Component, Cx, Event, Key, Keyed, Node, ViewCx};

/// A button's size, as a variant of its class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonSize {
    /// In a row or heading
    #[default]
    Small,
    /// In a bar, dialog or page header
    Large,
}

impl ButtonSize {
    /// The variant it is styled by.
    #[must_use]
    pub const fn variant(self) -> &'static str {
        match self {
            Self::Small => SMALL,
            Self::Large => LARGE,
        }
    }
}

/// What a button shows and how.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ButtonProps {
    pub key: Key,
    pub label: Option<String>,
    pub icon: Option<&'static str>,
    pub size: ButtonSize,
    pub disabled: bool,
    pub selected: bool,
    /// Variants added to the `button` class, for an app's own looks
    pub variants: Vec<&'static str>,
}

impl ButtonProps {
    /// A button keyed `key` with the words `label`.
    #[must_use]
    pub fn label(key: impl Into<Key>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: Some(label.into()),
            ..Self::default()
        }
    }

    /// A button keyed `key` showing icon `icon` alone.
    #[must_use]
    pub fn icon(key: impl Into<Key>, icon: &'static str) -> Self {
        Self {
            key: key.into(),
            icon: Some(icon),
            ..Self::default()
        }
    }
}

impl Keyed for ButtonProps {
    fn key(&self) -> &Key {
        &self.key
    }
}

/// What a button tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonMessage {
    Pressed,
}

/// The button component.
pub struct Button;

impl Component for Button {
    type Props = ButtonProps;
    type State = Interaction;
    type Message = ButtonMessage;

    fn update(
        props: &ButtonProps,
        state: &mut Interaction,
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<ButtonMessage> {
        state.set_disabled(props.disabled);
        state.set_selected(props.selected);
        state
            .handle(event, cx.bounds)
            .map(|_| ButtonMessage::Pressed)
    }

    fn view(props: &ButtonProps, state: &Interaction, cx: &ViewCx<'_>) -> Node {
        view::view(props, state, cx)
    }
}
