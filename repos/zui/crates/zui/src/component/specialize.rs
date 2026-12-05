//! [`Specialize`]: a component made from a base component without
//! copying it, by mapping its props to the base's, keeping state of its
//! own beside the base's, turning the base's messages into its own and
//! decorating the base's node. [`Specialized`] is the component it makes,
//! which can be specialised in turn.

use super::{Component, Cx, Node, ViewCx};
use crate::event::Event;
use std::marker::PhantomData;
use std::time::Instant;

/// How a component specialises `Base`.
pub trait Specialize {
    /// The component it builds on
    type Base: Component;
    /// What its owner gives it
    type Props;
    /// State of its own, beside the base's
    type Extra: Default;
    /// What it tells its owner
    type Message;

    /// The base's props for `props`, with its own state `extra`, at `now`.
    fn base_props(
        props: &Self::Props,
        extra: &Self::Extra,
        now: Instant,
    ) -> <Self::Base as Component>::Props;

    /// Handle `event` before the base does; a message here ends the
    /// update. Does nothing unless overridden.
    fn before(
        _props: &Self::Props,
        _extra: &mut Self::Extra,
        _event: &Event,
        _cx: &Cx<'_>,
    ) -> Option<Self::Message> {
        None
    }

    /// What the base's `message` means to its owner.
    fn on_message(
        props: &Self::Props,
        extra: &mut Self::Extra,
        message: <Self::Base as Component>::Message,
        cx: &Cx<'_>,
    ) -> Option<Self::Message>;

    /// The base's view, decorated: classes or variants added, wrapped.
    /// Returned as it is unless overridden.
    fn decorate(_props: &Self::Props, _extra: &Self::Extra, node: Node, _cx: &ViewCx<'_>) -> Node {
        node
    }
}

/// The state of a specialised component: the base's and its own.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Extended<B, E> {
    pub base: B,
    pub extra: E,
}

/// The component `S` makes. Never built; it is a type.
pub struct Specialized<S>(PhantomData<fn() -> S>);

impl<S: Specialize> Component for Specialized<S> {
    type Props = S::Props;
    type State = Extended<<S::Base as Component>::State, S::Extra>;
    type Message = S::Message;

    fn update(
        props: &Self::Props,
        state: &mut Self::State,
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<Self::Message> {
        if let Some(message) = S::before(props, &mut state.extra, event, cx) {
            return Some(message);
        }
        let base_props = S::base_props(props, &state.extra, cx.now);
        let message = S::Base::update(&base_props, &mut state.base, event, cx)?;
        S::on_message(props, &mut state.extra, message, cx)
    }

    fn view(props: &Self::Props, state: &Self::State, cx: &ViewCx<'_>) -> Node {
        let base_props = S::base_props(props, &state.extra, cx.now);
        let node = S::Base::view(&base_props, &state.base, cx);
        S::decorate(props, &state.extra, node, cx)
    }
}
