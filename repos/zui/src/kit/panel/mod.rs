//! A panel: a header (a title and optional action icon buttons) over a
//! body box its owner fills, a slot:
//! `Panel::view(&props, &state, cx).fill_slot([body])`. The actions are
//! [`IconButton`]s keyed under the panel's key, forwarded pointer events
//! at their own bounds; focus and keys are the owner's to route. Its
//! look comes from the `panel` rules.

mod style;
mod view;

#[cfg(test)]
mod tests;

pub use style::{rules, BODY, CLASS, HEADER, TITLE};

use crate::kit::icon_button::{IconButton, IconButtonProps};
use crate::{Component, Cx, Event, Key, Keyed, Node, ViewCx};

/// An action icon button's state.
pub type ActionState = <IconButton as Component>::State;

/// What a panel shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PanelProps {
    /// The panel's key; its header, body and actions are keyed under it
    pub key: Key,
    /// The header's words
    pub title: String,
    /// The icons of the header's action buttons, in order
    pub actions: Vec<&'static str>,
}

impl PanelProps {
    /// A panel keyed `key`, titled `title`, with no actions.
    #[must_use]
    pub fn new(key: impl Into<Key>, title: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            actions: Vec::new(),
        }
    }

    /// `self` with action buttons showing `icons`.
    #[must_use]
    pub fn actions(self, icons: impl IntoIterator<Item = &'static str>) -> Self {
        Self {
            actions: icons.into_iter().collect(),
            ..self
        }
    }

    /// The key of its header.
    #[must_use]
    pub fn header_key(&self) -> Key {
        self.key.child("header")
    }

    /// The key of the box its body is shown in.
    #[must_use]
    pub fn body_key(&self) -> Key {
        self.key.child("body")
    }

    /// The key of action `index`: `<panel key>/header/<index>`.
    #[must_use]
    pub fn action_key(&self, index: usize) -> Key {
        self.header_key().child(index)
    }

    /// The icon button props of action `index`, showing `icon`.
    #[must_use]
    pub fn action_props(&self, index: usize, icon: &'static str) -> IconButtonProps {
        IconButtonProps::new(self.action_key(index), icon)
    }
}

impl Keyed for PanelProps {
    fn key(&self) -> &Key {
        &self.key
    }
}

/// What a panel remembers.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PanelState {
    /// Each action button's state
    pub actions: Vec<ActionState>,
}

/// What a panel tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelMessage {
    /// Action `index` was pressed
    Action(usize),
}

/// The panel component.
pub struct Panel;

impl Component for Panel {
    type Props = PanelProps;
    type State = PanelState;
    type Message = PanelMessage;

    /// A pointer event is forwarded to each action at its bounds in
    /// `cx`'s frame ([`Cx::forward`]); other events do nothing.
    fn update(
        props: &PanelProps,
        state: &mut PanelState,
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<PanelMessage> {
        state
            .actions
            .resize(props.actions.len(), ActionState::default());
        if event.position().is_none() && *event != Event::PointerLeave {
            return None;
        }
        let mut pressed = None;
        let actions = props.actions.iter().zip(state.actions.iter_mut());
        for (index, (icon, action)) in actions.enumerate() {
            let button = props.action_props(index, icon);
            if cx.forward::<IconButton>(&button, action, event).is_some() {
                pressed = Some(index);
            }
        }
        pressed.map(PanelMessage::Action)
    }

    fn view(props: &PanelProps, state: &PanelState, cx: &ViewCx<'_>) -> Node {
        view::view(props, state, cx)
    }
}
