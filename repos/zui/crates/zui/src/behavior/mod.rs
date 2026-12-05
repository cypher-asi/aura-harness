//! Behaviors components attach as fields of their state instead of
//! writing them again: [`Interaction`], [`Drag`], [`Scroll`], anchoring
//! ([`anchor::place`]) and [`Focus`].

pub mod anchor;
mod drag;
mod focus;
mod interaction;
mod scroll;

pub use anchor::{place, Align, Placed, Placement, Side};
pub use drag::{Axis, Drag, DragEvent};
pub use focus::Focus;
pub use interaction::{Activated, Interaction};
pub use scroll::{Scroll, Thumb};
