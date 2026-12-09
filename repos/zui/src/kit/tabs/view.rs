//! The tab strip's node tree.

use super::style::{CLASS, INDICATOR, TAB};
use super::{TabsProps, TabsState};
use crate::component::{CrossAlign, Cursor, Sizing};
use crate::{Node, State, ViewCx};

/// A stack of the indicator under the row of tabs, under the `tabs`
/// class, focused while the strip has focus.
pub(super) fn view(props: &TabsProps, state: &TabsState, cx: &ViewCx<'_>) -> Node {
    let shown = state.shown(props.selected);
    let row = Node::row().children(
        props
            .labels
            .iter()
            .enumerate()
            .map(|(index, label)| tab(props, state, index, label, shown)),
    );
    let node = Node::stack()
        .key(&props.key)
        .class(CLASS)
        .state(State::Focused, state.focused);
    match indicator(props, state, cx) {
        Some(indicator) => node.child(indicator).child(row),
        None => node.child(row),
    }
}

/// Tab `index`: its label, selected while shown, hovered under the
/// pointer: the hit region.
fn tab(props: &TabsProps, state: &TabsState, index: usize, label: &str, shown: usize) -> Node {
    let states = state
        .tabs
        .get(index)
        .map(|t| t.states())
        .unwrap_or_default();
    Node::row()
        .key(props.tab_key(index))
        .class(TAB)
        .states(states)
        .state(State::Selected, index == shown)
        .align(CrossAlign::Center)
        .hit(Cursor::Pointer)
        .child(Node::text(label))
}

/// The indicator where its slide is at `cx.now`: moved from the strip's
/// corner to the tab's and sized as a share of the strip, so it covers
/// the tab it is at. `None` until a frame has shown the selected tab.
fn indicator(props: &TabsProps, state: &TabsState, cx: &ViewCx<'_>) -> Option<Node> {
    let at = state.indicator?.value(cx.now);
    let strip = state.strip;
    let share = |part: f32, whole: f32| if whole > 0.0 { part / whole } else { 0.0 };
    Some(
        Node::column()
            .key(props.indicator_key())
            .class(INDICATOR)
            .offset(at.origin().minus(strip.origin()))
            .width(Sizing::Share(share(at.w, strip.w)))
            .height(Sizing::Share(share(at.h, strip.h))),
    )
}
