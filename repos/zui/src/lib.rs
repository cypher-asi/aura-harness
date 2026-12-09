//! zui: a component framework for UIs drawn by a GPU or in a terminal.
//!
//! The design is in `repos/zui/docs/design.md`. In short:
//!
//! - [`component`]: a [`Component`] is logic (`update`, pure, told the
//!   time) and presentation (`view`, a [`Node`] tree of classes, variants
//!   and states, never colours or sizes), kept apart. [`Specialize`]
//!   makes a component out of another without copying it.
//! - [`style`]: the look, CSS-like in typed Rust: tokens, selectors,
//!   sheets, the cascade and themes.
//! - [`motion`]: the one way anything moves: [`Transition`] and the
//!   motions on it, turned round mid-flight without a jump.
//! - [`behavior`]: interaction, drag, scroll, anchoring and focus.
//! - [`layout`] and [`paint`]: a flex layout in abstract units and the
//!   [`DisplayList`] any backend draws.
//! - [`kit`]: the standard components, one folder each, and the default
//!   theme ([`kit::theme`]).
//!
//! zui uses only the standard library and never reads a clock.

pub mod behavior;
pub mod component;
pub mod event;
pub mod geom;
pub mod kit;
pub mod layout;
pub mod motion;
pub mod paint;
pub mod style;

pub use component::{Component, Cx, Key, Node, Specialize, Specialized, ViewCx};
pub use event::Event;
pub use geom::{Color, Edges, Point, Rect, Size};
pub use motion::{MotionSpec, Transition};
pub use paint::DisplayList;
pub use style::{Selector, State, StateSet, StyleSheet, Theme};

use layout::TextMeasure;
use std::collections::HashMap;

/// A painted frame: its display list and where each keyed node went,
/// for hit-testing and the next update's [`Cx::bounds`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Frame {
    pub list: DisplayList,
    bounds: HashMap<Key, Rect>,
}

impl Frame {
    /// Where the node keyed `key` was laid out; an empty rectangle for a
    /// key the frame doesn't hold, which no point is inside.
    #[must_use]
    pub fn bounds(&self, key: &Key) -> Rect {
        self.bounds.get(key).copied().unwrap_or_default()
    }

    /// Whether the frame holds a node keyed `key`.
    #[must_use]
    pub fn has(&self, key: &Key) -> bool {
        self.bounds.contains_key(key)
    }

    /// The topmost hit region's key under `at`.
    #[must_use]
    pub fn hit(&self, at: Point) -> Option<&Key> {
        self.list.hit(at).map(|(key, _)| key)
    }
}

/// Style `root` with `theme`, lay it out in `area` with text measured by
/// `measure`, and paint it.
#[must_use]
pub fn render(root: &Node, theme: &Theme, area: Rect, measure: &dyn TextMeasure) -> Frame {
    let styled = layout::style_tree(root, theme, &style::ComputedStyle::default());
    let laid = layout::layout(styled, area, measure);
    let (list, bounds) = paint::paint(&laid);
    Frame { list, bounds }
}

/// Render component `C`'s view of `props` and `state` at `cx`, with
/// `cx`'s theme.
#[must_use]
pub fn render_component<C: Component>(
    props: &C::Props,
    state: &C::State,
    cx: &ViewCx<'_>,
    area: Rect,
    measure: &dyn TextMeasure,
) -> Frame {
    render(&C::view(props, state, cx), cx.theme, area, measure)
}
