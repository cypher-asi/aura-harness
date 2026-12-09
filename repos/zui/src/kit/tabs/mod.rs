//! Tabs: a strip of tab labels, one of them shown, with an indicator
//! that slides to the shown tab on a [`Transition`] on the theme's
//! standard motion ([`Cx::motion`]), sent on mid-flight when the
//! selection changes again. A click selects a tab; Left and Right move
//! the selection while the strip has focus. Its look comes from the
//! `tabs` rules.
//!
//! Besides its indicator's place on screen, a strip keeps its accent in
//! tab-index space ([`TabsAccent`]), for a backend that lights each tab
//! over the share of it the accent covers, as a terminal's cells do.

mod accent;
mod style;
mod view;

#[cfg(test)]
mod tests;

pub use accent::{AccentSpan, TabsAccent, ACCENT_MOTION, ACCENT_SWIPE};
pub use style::{rules, CLASS, INDICATOR, TAB};

use crate::behavior::Interaction;
use crate::event::{Key as KeyPress, KeyCode};
use crate::geom::Rect;
use crate::{Component, Cx, Event, Key, Keyed, Node, Transition, ViewCx};

/// What a tab strip shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TabsProps {
    /// The strip's key; each tab is keyed under it
    pub key: Key,
    /// Each tab's words, in order
    pub labels: Vec<String>,
    /// The tab shown at first, until its first update
    pub selected: usize,
}

impl TabsProps {
    /// A strip keyed `key` of tabs labelled `labels`, the first shown.
    #[must_use]
    pub fn new(key: impl Into<Key>, labels: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            key: key.into(),
            labels: labels.into_iter().map(Into::into).collect(),
            selected: 0,
        }
    }

    /// The key of tab `index`: `<strip key>/<index>`.
    #[must_use]
    pub fn tab_key(&self, index: usize) -> Key {
        self.key.child(index)
    }

    /// The key of the indicator.
    #[must_use]
    pub fn indicator_key(&self) -> Key {
        self.key.child("indicator")
    }

    /// The last tab's index; 0 for a strip of none.
    fn last(&self) -> usize {
        self.labels.len().saturating_sub(1)
    }
}

impl Keyed for TabsProps {
    fn key(&self) -> &Key {
        &self.key
    }
}

/// What a tab strip remembers.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TabsState {
    /// The tab shown; `None` until its first update takes the props'
    pub selected: Option<usize>,
    /// Each tab's hover and press
    pub tabs: Vec<Interaction>,
    /// Whether the strip has focus
    pub focused: bool,
    /// Where the strip was laid out at its last update
    pub strip: Rect,
    /// The indicator's place on screen, sliding between tabs; `None`
    /// until a frame has shown the selected tab
    pub indicator: Option<Transition<Rect>>,
    /// The accent in tab-index space, swiping to the shown tab; `None`
    /// until the first update
    pub accent: Option<TabsAccent>,
}

impl TabsState {
    /// The tab shown; `initially` before its first update.
    #[must_use]
    pub fn shown(&self, initially: usize) -> usize {
        self.selected.unwrap_or(initially)
    }
}

/// What a tab strip tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabsMessage {
    /// Another tab was selected
    Selected(usize),
}

/// The tab strip component.
pub struct Tabs;

impl Component for Tabs {
    type Props = TabsProps;
    type State = TabsState;
    type Message = TabsMessage;

    /// Each tab is fed pointer events at its bounds in `cx`'s frame
    /// ([`Cx::child`]); the strip takes focus and, while focused, Left
    /// and Right. A new selection sends the indicator to its tab.
    fn update(
        props: &TabsProps,
        state: &mut TabsState,
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<TabsMessage> {
        state.strip = cx.bounds;
        state
            .tabs
            .resize(props.labels.len(), Interaction::default());
        let before = state.shown(props.selected).min(props.last());
        state.selected = Some(before);
        let wanted = match event {
            Event::Focus(focused) => {
                state.focused = *focused;
                None
            }
            Event::Key(key) => stepped(props, state, *key),
            _ => clicked(props, state, event, cx),
        };
        let chosen = wanted.filter(|&index| index != before);
        if chosen.is_some() {
            state.selected = chosen;
        }
        follow(props, state, cx, chosen.is_some());
        chosen.map(TabsMessage::Selected)
    }

    fn view(props: &TabsProps, state: &TabsState, cx: &ViewCx<'_>) -> Node {
        view::view(props, state, cx)
    }
}

/// The tab Left or Right moves to while focused, stopping at the ends.
fn stepped(props: &TabsProps, state: &TabsState, key: KeyPress) -> Option<usize> {
    if !state.focused || key.modifiers.any() {
        return None;
    }
    let at = state.shown(props.selected);
    match key.code {
        KeyCode::Left => at.checked_sub(1),
        KeyCode::Right => (at < props.last()).then_some(at + 1),
        _ => None,
    }
}

/// The tab `event` clicked, each tab fed it at its last bounds.
fn clicked(props: &TabsProps, state: &mut TabsState, event: &Event, cx: &Cx<'_>) -> Option<usize> {
    let mut chosen = None;
    for (index, tab) in state.tabs.iter_mut().enumerate() {
        let bounds = cx.child(&props.tab_key(index)).bounds;
        if tab.handle(event, bounds).is_some() {
            chosen = Some(index);
        }
    }
    chosen
}

/// Point the indicator at the shown tab's bounds in the last frame:
/// placed there the first time, sent there (mid-flight too) when the
/// selection `changed`, moved there at once when the strip was laid out
/// anew while it rested.
fn follow(props: &TabsProps, state: &mut TabsState, cx: &Cx<'_>, changed: bool) {
    let shown = state.shown(props.selected);
    state
        .accent
        .get_or_insert_with(|| TabsAccent::rest(shown))
        .retarget(shown, cx.now);
    let key = props.tab_key(shown);
    if !cx.frame.is_some_and(|frame| frame.has(&key)) {
        return;
    }
    let to = cx.child(&key).bounds;
    match &mut state.indicator {
        None => state.indicator = Some(Transition::settled(to, cx.motion())),
        Some(slide) if changed => slide.retarget(to, cx.now),
        Some(slide) if !slide.running(cx.now) && slide.target() != to => slide.jump(to),
        Some(_) => {}
    }
}
