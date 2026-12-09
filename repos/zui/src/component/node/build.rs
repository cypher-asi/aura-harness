//! The builder methods of [`Node`].

use super::{Animated, CrossAlign, Cursor, Justify, Key, Node, Sizing};
use crate::geom::{Color, Point, Rect};
use crate::style::{State, StateSet};

impl Node {
    /// `self` keyed `key`.
    #[must_use]
    pub fn key(mut self, key: impl Into<Key>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// `self` with class `class` too.
    #[must_use]
    pub fn class(mut self, class: &'static str) -> Self {
        self.classes.push(class);
        self
    }

    /// `self` with variant `variant` too.
    #[must_use]
    pub fn variant(mut self, variant: &'static str) -> Self {
        self.variants.push(variant);
        self
    }

    /// `self` with variant `variant` when `on`.
    #[must_use]
    pub fn variant_if(self, variant: &'static str, on: bool) -> Self {
        if on {
            self.variant(variant)
        } else {
            self
        }
    }

    /// `self` in `state` too when `on`.
    #[must_use]
    pub const fn state(mut self, state: State, on: bool) -> Self {
        self.states = self.states.set(state, on);
        self
    }

    /// `self` in every state of `states` too.
    #[must_use]
    pub const fn states(mut self, states: StateSet) -> Self {
        self.states = self.states.union(states);
        self
    }

    /// `self` with `child` after its children.
    #[must_use]
    pub fn child(mut self, child: Self) -> Self {
        self.children.push(child);
        self
    }

    /// `self` with `children` after its children.
    #[must_use]
    pub fn children(mut self, children: impl IntoIterator<Item = Self>) -> Self {
        self.children.extend(children);
        self
    }

    /// `self` sized `width` across.
    #[must_use]
    pub const fn width(mut self, width: Sizing) -> Self {
        self.width = width;
        self
    }

    /// `self` sized `height` down.
    #[must_use]
    pub const fn height(mut self, height: Sizing) -> Self {
        self.height = height;
        self
    }

    /// `self` taking the room left across.
    #[must_use]
    pub const fn fill_width(self) -> Self {
        self.width(Sizing::Fill(1))
    }

    /// `self` taking the room left down.
    #[must_use]
    pub const fn fill_height(self) -> Self {
        self.height(Sizing::Fill(1))
    }

    /// `self` with its children placed `justify` along its axis.
    #[must_use]
    pub const fn justify(mut self, justify: Justify) -> Self {
        self.justify = justify;
        self
    }

    /// `self` with its children placed `align` across its axis.
    #[must_use]
    pub const fn align(mut self, align: CrossAlign) -> Self {
        self.align = align;
        self
    }

    /// `self` cutting its children to its box.
    #[must_use]
    pub const fn clip(mut self) -> Self {
        self.clip = true;
        self
    }

    /// `self` placed at `rect` from its parent's top left corner, out of
    /// its parent's flow ([`Node::placed`]).
    #[must_use]
    pub const fn place(mut self, rect: Rect) -> Self {
        self.placed = Some(rect);
        self
    }

    /// `self` with its text and icons in `color`, a colour its data gives
    /// it ([`Node::tint`]).
    #[must_use]
    pub const fn tint(mut self, color: Color) -> Self {
        self.tint = Some(color);
        self
    }

    /// `self` with its animated values `animated`.
    #[must_use]
    pub const fn animated(mut self, animated: Animated) -> Self {
        self.animated = animated;
        self
    }

    /// `self` faded to `opacity`.
    #[must_use]
    pub const fn opacity(mut self, opacity: f32) -> Self {
        self.animated.opacity = opacity;
        self
    }

    /// `self` moved by `offset`.
    #[must_use]
    pub const fn offset(mut self, offset: Point) -> Self {
        self.animated.offset = offset;
        self
    }

    /// `self` scaled by `scale` about its middle.
    #[must_use]
    pub const fn scale(mut self, scale: f32) -> Self {
        self.animated.scale = scale;
        self
    }

    /// `self` showing `fraction` of its height.
    #[must_use]
    pub const fn reveal(mut self, fraction: f32) -> Self {
        self.animated.reveal = Some(fraction);
        self
    }

    /// `self` a hit region with the pointer `cursor`.
    #[must_use]
    pub const fn hit(mut self, cursor: Cursor) -> Self {
        self.hit = Some(cursor);
        self
    }

    /// `self` the slot its component's owner fills with children
    /// ([`Node::fill_slot`]).
    #[must_use]
    pub const fn slot(mut self) -> Self {
        self.slot = true;
        self
    }
}
