//! A popup: a card beside an anchor, placed by [`place`] to stay on
//! screen, entering and leaving on a [`Presence`] on the theme's
//! standard motion. It shows while its owner says it is open; Escape,
//! or a press outside the card while it shows, asks the owner to close
//! it. The card is a slot: its owner moves the content in,
//! `Popup::view(&props, &state, cx).fill_slot([content])`, and a hidden
//! popup, which has no card, drops it. Its look comes from the `popup`
//! rules; [`crate::kit::Tooltip`] specialises it.

mod style;
mod view;

#[cfg(test)]
mod tests;

pub use style::{rules, CARD, CLASS};

use crate::behavior::{place, Placed, Placement};
use crate::event::KeyCode;
use crate::geom::{Rect, Size};
use crate::motion::Presence;
use crate::{Component, Cx, Event, Key, Keyed, Node, ViewCx};

/// Where a popup shows and whether.
#[derive(Debug, Clone, PartialEq)]
pub struct PopupProps {
    /// The key of the layer it is laid out in
    pub key: Key,
    /// What it goes beside, in the coordinates the popup's layer is laid
    /// out from
    pub anchor: Rect,
    /// Which side of the anchor it wants, and how it lines up there
    pub placement: Placement,
    /// What it stays inside
    pub viewport: Rect,
    /// Whether it shows; its update enters or exits to follow
    pub open: bool,
}

impl PopupProps {
    /// A closed popup keyed `key`, wanting `placement` beside `anchor`
    /// inside `viewport`.
    #[must_use]
    pub fn new(key: impl Into<Key>, anchor: Rect, placement: Placement, viewport: Rect) -> Self {
        Self {
            key: key.into(),
            anchor,
            placement,
            viewport,
            open: false,
        }
    }

    /// The key of its card, whose bounds it is measured and hit by.
    #[must_use]
    pub fn card_key(&self) -> Key {
        self.key.child("card")
    }
}

impl Keyed for PopupProps {
    fn key(&self) -> &Key {
        &self.key
    }
}

/// What a popup remembers.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PopupState {
    /// Its enter and exit; `None` until its first update makes it on the
    /// theme's motion ([`Cx::motion`])
    pub presence: Option<Presence>,
    /// Its card's size in the last frame that laid the card out; zero
    /// before any did
    pub size: Size,
}

impl PopupState {
    /// Whether it is shown or entering.
    #[must_use]
    pub fn is_wanted(&self) -> bool {
        self.presence.is_some_and(|p| p.is_wanted())
    }

    /// Where its card goes for `props`, at the card's last size.
    #[must_use]
    pub fn placed(&self, props: &PopupProps) -> Placed {
        place(props.anchor, self.size, props.viewport, props.placement)
    }
}

/// What a popup tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupMessage {
    /// Escape, or a press outside the card while it showed: close it
    Dismissed,
}

/// The popup component.
pub struct Popup;

impl Component for Popup {
    type Props = PopupProps;
    type State = PopupState;
    type Message = PopupMessage;

    /// Keeps the card's size from `cx`'s frame ([`Cx::child`]), enters
    /// or exits to follow `props.open`, and while it shows asks to be
    /// closed on Escape or a press outside the card.
    fn update(
        props: &PopupProps,
        state: &mut PopupState,
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<PopupMessage> {
        let card_key = props.card_key();
        let card = cx
            .frame
            .is_some_and(|frame| frame.has(&card_key))
            .then(|| cx.child(&card_key).bounds);
        if let Some(card) = card {
            state.size = card.size();
        }
        let presence = state
            .presence
            .get_or_insert_with(|| Presence::hidden(cx.motion()));
        if props.open != presence.is_wanted() {
            if props.open {
                presence.show(cx.now);
            } else {
                presence.hide(cx.now);
            }
            return None;
        }
        (presence.is_wanted() && dismisses(event, card)).then_some(PopupMessage::Dismissed)
    }

    fn view(props: &PopupProps, state: &PopupState, cx: &ViewCx<'_>) -> Node {
        view::view(props, state, cx)
    }
}

/// Whether `event` closes a showing popup whose card was laid out at
/// `card`: Escape, or a press outside the card. A card not laid out yet
/// is never pressed outside of.
fn dismisses(event: &Event, card: Option<Rect>) -> bool {
    match event {
        Event::Key(key) => key.code == KeyCode::Escape,
        Event::PointerDown { at, .. } => card.is_some_and(|card| !card.contains(*at)),
        _ => false,
    }
}
