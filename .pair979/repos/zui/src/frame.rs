//! [`render`]: a node tree styled, laid out and painted into a [`Frame`].

use crate::component::{Component, Key, Node, ViewCx};
use crate::geom::{Point, Rect};
use crate::layout::{self, TextMeasure};
use crate::paint::{self, DisplayList};
use crate::style::{self, Theme};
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
