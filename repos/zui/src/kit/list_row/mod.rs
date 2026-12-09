//! A list row: an icon, a name, an optional detail and an optional
//! trailing meta text, clicked with the pointer or activated with Enter
//! or Space while focused. Its hover, selection and disabled look come
//! from its [`Interaction`] and the `list-row` rules; [`crate::kit::list::List`]
//! shows a scrolling column of them.

mod style;
mod view;

#[cfg(test)]
mod tests;

pub use style::{rules, CLASS, DETAIL, ICON, META, NAME};

use crate::behavior::Interaction;
use crate::{Component, Cx, Event, Key, Keyed, Node, ViewCx};

/// What a list row shows.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ListRowProps {
    pub key: Key,
    /// The icon before the name, by name
    pub icon: Option<&'static str>,
    pub name: String,
    /// Secondary words after the name
    pub detail: Option<String>,
    /// Words at the row's end: a count, a time, a size
    pub meta: Option<String>,
    /// Whether it takes no input
    pub disabled: bool,
}

impl ListRowProps {
    /// A row keyed `key` naming `name`, with nothing else.
    #[must_use]
    pub fn new(key: impl Into<Key>, name: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            ..Self::default()
        }
    }
}

impl Keyed for ListRowProps {
    fn key(&self) -> &Key {
        &self.key
    }
}

/// What a list row tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListRowMessage {
    /// It was clicked, or Enter or Space pressed while it had focus
    Activated,
}

/// The list row component. Its state is its [`Interaction`]; an owner
/// selects it with [`Interaction::set_selected`].
pub struct ListRow;

impl Component for ListRow {
    type Props = ListRowProps;
    type State = Interaction;
    type Message = ListRowMessage;

    fn update(
        props: &ListRowProps,
        state: &mut Interaction,
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<ListRowMessage> {
        state.set_disabled(props.disabled);
        state
            .handle(event, cx.bounds)
            .map(|_| ListRowMessage::Activated)
    }

    fn view(props: &ListRowProps, state: &Interaction, cx: &ViewCx<'_>) -> Node {
        view::view(props, state, cx)
    }
}
