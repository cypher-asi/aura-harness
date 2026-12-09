//! A tooltip: a [`Popup`] of a few words beside an anchor, shown once
//! the pointer has rested on the anchor for the theme's
//! `duration.tooltip-delay` and hidden when it leaves. A specialisation
//! of [`Popup`]: the base's logic and view, with the hover's start of
//! its own and the `tooltip` class added.

mod style;

#[cfg(test)]
mod tests;

pub use style::rules;

use crate::behavior::{Align, Placement, Side};
use crate::component::{Specialize, Specialized};
use crate::event::KeyCode;
use crate::geom::Rect;
use crate::kit::popup::{Popup, PopupMessage, PopupProps};
use crate::style::token::DURATION_TOOLTIP_DELAY;
use crate::{Cx, Event, Key, Node, ViewCx};
use std::time::{Duration, Instant};

/// The default wait before a tooltip shows, when the theme has no
/// `duration.tooltip-delay`.
const DELAY: Duration = Duration::from_millis(500);

/// Where a tooltip goes: above its anchor, centred on it.
const PLACEMENT: Placement = Placement {
    side: Side::Top,
    align: Align::Center,
    gap: 0.0,
};

/// What a tooltip shows and where.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TooltipProps {
    /// The key of the layer it is laid out in
    pub key: Key,
    /// What it explains: the pointer resting here shows it
    pub anchor: Rect,
    /// What it stays inside
    pub viewport: Rect,
    /// Its words
    pub text: String,
}

impl TooltipProps {
    /// A tooltip keyed `key` saying `text` about `anchor`, inside
    /// `viewport`.
    #[must_use]
    pub fn new(key: impl Into<Key>, anchor: Rect, viewport: Rect, text: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            anchor,
            viewport,
            text: text.into(),
        }
    }
}

/// A tooltip's own state: the pointer's rest on the anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Hover {
    /// When the pointer came onto the anchor; `None` while it is off it
    pub since: Option<Instant>,
    /// How long it rests before the tooltip shows, as the theme said at
    /// the last update
    pub delay: Duration,
}

impl Hover {
    /// Whether the pointer has rested on the anchor long enough at
    /// `now`.
    #[must_use]
    pub fn is_due(&self, now: Instant) -> bool {
        self.since
            .is_some_and(|since| now.saturating_duration_since(since) >= self.delay)
    }
}

/// How [`Tooltip`] specialises [`Popup`].
pub struct TooltipSpec;

impl Specialize for TooltipSpec {
    type Base = Popup;
    type Props = TooltipProps;
    type Extra = Hover;
    type Message = PopupMessage;

    fn base_props(props: &TooltipProps, hover: &Hover, now: Instant) -> PopupProps {
        PopupProps {
            open: hover.is_due(now),
            ..PopupProps::new(
                props.key.clone(),
                props.anchor,
                PLACEMENT,
                props.viewport,
                Node::text(props.text.clone()),
            )
        }
    }

    /// Starts the hover when the pointer comes onto the anchor and ends
    /// it when it leaves, presses or Escape is pressed, so the popup
    /// follows in the same update.
    fn before(
        props: &TooltipProps,
        hover: &mut Hover,
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<PopupMessage> {
        hover.delay = cx.duration(DURATION_TOOLTIP_DELAY, DELAY);
        match event {
            Event::PointerMove(at) if props.anchor.contains(*at) => {
                hover.since.get_or_insert(cx.now);
            }
            Event::PointerMove(_) | Event::PointerLeave | Event::PointerDown { .. } => {
                hover.since = None;
            }
            Event::Key(key) if key.code == KeyCode::Escape => hover.since = None,
            _ => {}
        }
        None
    }

    fn on_message(
        _: &TooltipProps,
        _: &mut Hover,
        message: PopupMessage,
        _: &Cx<'_>,
    ) -> Option<PopupMessage> {
        Some(message)
    }

    fn decorate(_: &TooltipProps, _: &Hover, mut node: Node, _: &ViewCx<'_>) -> Node {
        for card in &mut node.children {
            card.variants.push("tooltip");
        }
        node.class("tooltip")
    }
}

/// The tooltip component.
pub type Tooltip = Specialized<TooltipSpec>;
