//! A list heading: one row of a label in capitals, an optional count,
//! an optional fold chevron when it folds what follows, and an optional
//! trailing action, an [`IconButton`] keyed under the heading's key.
//! Clicked (or Enter or Space while focused) a foldable heading is
//! toggled; its owner keeps whether it is open. Its look comes from the
//! `list-heading` rules.

mod style;
mod view;

#[cfg(test)]
mod tests;

pub use style::{rules, CHEVRON, CLASS, COUNT, LABEL};

use crate::behavior::Interaction;
use crate::kit::icon_button::{IconButton, IconButtonProps};
use crate::{Component, Cx, Event, Key, Keyed, Node, ViewCx};

/// What a list heading shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ListHeadingProps {
    pub key: Key,
    /// Its words, set in capitals by its style
    pub label: String,
    /// A count after the label, as text
    pub count: Option<String>,
    /// Whether it folds what follows it: it shows the chevron and is
    /// toggled when clicked
    pub foldable: bool,
    /// Whether what it folds is open
    pub open: bool,
    /// The trailing action's icon, by name
    pub action: Option<&'static str>,
}

impl ListHeadingProps {
    /// A heading keyed `key` with the words `label`, and nothing else.
    #[must_use]
    pub fn new(key: impl Into<Key>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            ..Self::default()
        }
    }

    /// The key of its trailing action.
    #[must_use]
    pub fn action_key(&self) -> Key {
        self.key.child("action")
    }

    /// Its trailing action's props, when it has one.
    #[must_use]
    pub fn action_props(&self) -> Option<IconButtonProps> {
        self.action
            .map(|icon| IconButtonProps::new(self.action_key(), icon))
    }
}

impl Keyed for ListHeadingProps {
    fn key(&self) -> &Key {
        &self.key
    }
}

/// What a list heading remembers.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ListHeadingState {
    /// The heading's hover, press and focus, while it is foldable
    pub heading: Interaction,
    /// The trailing action's state
    pub action: <IconButton as Component>::State,
}

/// What a list heading tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListHeadingMessage {
    /// A foldable heading was clicked or activated: open or close what
    /// it folds
    Toggled,
    /// Its trailing action was pressed
    Action,
}

/// The list heading component.
pub struct ListHeading;

impl Component for ListHeading {
    type Props = ListHeadingProps;
    type State = ListHeadingState;
    type Message = ListHeadingMessage;

    /// Pointer events are forwarded to the action at its bounds in `cx`'s
    /// frame ([`Cx::forward`]); over the action, the heading sees the
    /// pointer leave, so a click there never toggles it.
    fn update(
        props: &ListHeadingProps,
        state: &mut ListHeadingState,
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<ListHeadingMessage> {
        let action_bounds = cx.child(&props.action_key()).bounds;
        let over_action = props.action.is_some()
            && event
                .position()
                .is_some_and(|at| action_bounds.contains(at));
        if props.foldable {
            let seen = if over_action {
                Event::PointerLeave
            } else {
                event.clone()
            };
            if state.heading.handle(&seen, cx.bounds).is_some() {
                return Some(ListHeadingMessage::Toggled);
            }
        }
        let action = props.action_props().filter(|_| is_pointer(event))?;
        cx.forward::<IconButton>(&action, &mut state.action, event)
            .map(|_| ListHeadingMessage::Action)
    }

    fn view(props: &ListHeadingProps, state: &ListHeadingState, cx: &ViewCx<'_>) -> Node {
        view::view(props, state, cx)
    }
}

/// Whether `event` is the pointer's, the only kind the action is fed:
/// keys and focus go to the heading.
const fn is_pointer(event: &Event) -> bool {
    matches!(
        event,
        Event::PointerMove(_)
            | Event::PointerDown { .. }
            | Event::PointerUp { .. }
            | Event::PointerLeave
    )
}
