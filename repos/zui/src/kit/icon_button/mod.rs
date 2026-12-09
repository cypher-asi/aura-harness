//! An icon button: a [`Button`] showing an icon alone in the icon
//! button's square. A specialisation of [`Button`]: the base's logic
//! and view, with the `icon-button` class added.

mod style;
mod view;

#[cfg(test)]
mod tests;

pub use style::{rules, CLASS};

use crate::component::{Specialize, Specialized};
use crate::kit::button::{Button, ButtonMessage, ButtonProps, ButtonSize};
use crate::{Cx, Key, Keyed, Node, ViewCx};
use std::time::Instant;

/// What an icon button shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IconButtonProps {
    pub key: Key,
    pub icon: &'static str,
    pub disabled: bool,
    pub selected: bool,
}

impl IconButtonProps {
    /// An icon button keyed `key` showing `icon`.
    #[must_use]
    pub fn new(key: impl Into<Key>, icon: &'static str) -> Self {
        Self {
            key: key.into(),
            icon,
            ..Self::default()
        }
    }
}

impl Keyed for IconButtonProps {
    fn key(&self) -> &Key {
        &self.key
    }
}

/// How [`IconButton`] specialises [`Button`].
pub struct IconButtonSpec;

impl Specialize for IconButtonSpec {
    type Base = Button;
    type Props = IconButtonProps;
    type Extra = ();
    type Message = ButtonMessage;

    fn base_props(props: &IconButtonProps, _: &(), _: Instant) -> ButtonProps {
        ButtonProps {
            key: props.key.clone(),
            label: None,
            icon: Some(props.icon),
            size: ButtonSize::Small,
            disabled: props.disabled,
            selected: props.selected,
            variants: Vec::new(),
        }
    }

    fn on_message(
        _: &IconButtonProps,
        _: &mut (),
        message: ButtonMessage,
        _: &Cx<'_>,
    ) -> Option<ButtonMessage> {
        Some(message)
    }

    fn decorate(_: &IconButtonProps, _: &(), node: Node, _: &ViewCx<'_>) -> Node {
        view::decorate(node)
    }
}

/// The icon button component.
pub type IconButton = Specialized<IconButtonSpec>;
