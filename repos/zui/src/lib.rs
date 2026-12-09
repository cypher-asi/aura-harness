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
mod frame;
pub mod geom;
pub mod kit;
pub mod layout;
pub mod motion;
pub mod paint;
pub mod style;

pub use component::{Component, Cx, Key, Keyed, Node, Specialize, Specialized, ViewCx};
pub use event::Event;
pub use frame::{render, render_component, Frame};
pub use geom::{Color, Edges, Point, Rect, Size};
pub use motion::{MotionSpec, Transition};
pub use paint::DisplayList;
pub use style::{Selector, State, StateSet, StyleSheet, Theme};
