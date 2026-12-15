//! A collapsible: a header (a fold icon and a title) that opens and
//! closes a body, clicked with the pointer or activated with Enter or
//! Space while focused. The body box is a slot its owner fills:
//! `Collapsible::view(&props, &state, cx).fill_slot([body])`. It folds on
//! an [`Expand`] on the theme's standard motion, shown in part while it
//! folds and left out once closed, when a fill drops the body. Its look
//! comes from the `collapsible` rules.

mod style;
mod view;

#[cfg(test)]
mod tests;

pub use style::{rules, BODY, CLASS, HEADER};

use crate::behavior::Interaction;
use crate::motion::Expand;
use crate::{Component, Cx, Event, Key, Keyed, Node, ViewCx};

/// What a collapsible shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CollapsibleProps {
    pub key: Key,
    /// The header's words
    pub title: String,
    /// Whether it starts open, until its first update makes its fold
    pub open: bool,
}

impl CollapsibleProps {
    /// A closed collapsible keyed `key`, titled `title`.
    #[must_use]
    pub fn new(key: impl Into<Key>, title: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            open: false,
        }
    }

    /// The key of its header, where it is clicked.
    #[must_use]
    pub fn header_key(&self) -> Key {
        self.key.child("header")
    }

    /// The key of the box its body is shown in.
    #[must_use]
    pub fn body_key(&self) -> Key {
        self.key.child("body")
    }
}

impl Keyed for CollapsibleProps {
    fn key(&self) -> &Key {
        &self.key
    }
}

/// What a collapsible remembers.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CollapsibleState {
    /// Its fold; `None` until its first update makes it on the theme's
    /// motion ([`Cx::motion`])
    pub fold: Option<Expand>,
    /// The header's hover, press and focus
    pub header: Interaction,
}

impl CollapsibleState {
    /// Whether it is open or opening; `initially` before its fold is
    /// made.
    #[must_use]
    pub fn is_open(&self, initially: bool) -> bool {
        self.fold.map_or(initially, |fold| fold.is_open())
    }
}

/// What a collapsible tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollapsibleMessage {
    /// It started opening (`true`) or closing
    Toggled(bool),
}

/// The collapsible component.
pub struct Collapsible;

impl Component for Collapsible {
    type Props = CollapsibleProps;
    type State = CollapsibleState;
    type Message = CollapsibleMessage;

    /// The header is fed `event` at its bounds in `cx`'s frame
    /// ([`Cx::child`]); activated, it turns the fold round.
    fn update(
        props: &CollapsibleProps,
        state: &mut CollapsibleState,
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<CollapsibleMessage> {
        let fold = state
            .fold
            .get_or_insert_with(|| Expand::new(props.open, cx.motion()));
        let header = cx.child(&props.header_key());
        state.header.handle(event, header.bounds)?;
        fold.toggle(cx.now);
        Some(CollapsibleMessage::Toggled(fold.is_open()))
    }

    fn view(props: &CollapsibleProps, state: &CollapsibleState, cx: &ViewCx<'_>) -> Node {
        view::view(props, state, cx)
    }
}
