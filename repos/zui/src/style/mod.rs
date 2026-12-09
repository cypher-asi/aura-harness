//! The style system: CSS-like, written as typed Rust.
//!
//! - [`Token`]s are named values (colours, lengths, type styles,
//!   shadows, durations, easings), as CSS custom properties are.
//! - A [`Value`] is a token or a literal.
//! - A [`Selector`] picks nodes by class, variants and [`State`]s.
//! - A [`StyleSheet`] holds rules; the cascade orders them by
//!   specificity (states named, then variants named), then sheet order.
//! - A [`Theme`] is tokens and a sheet; [`Theme::extend`] overrides
//!   either, and [`Theme::check`] lists tokens rules name but the theme
//!   lacks.
//! - [`ComputedStyle`] is a node's look with every token resolved; text
//!   colour and style are inherited from the parent.

mod computed;
mod decl;
mod selector;
mod sheet;
mod theme;
pub mod token;
mod value;

pub use computed::{Border, ComputedStyle, Sides, TextAlign};
pub use decl::{BorderValue, Declarations, TransitionValue};
pub use selector::{Selector, State, StateSet};
pub use sheet::{Rule, StyleSheet};
pub use theme::{MissingToken, Theme};
pub use token::{Family, Shadow, TextStyle, Token, TokenKind, TokenValue, Tokens, Weight};
pub use value::{FromToken, Value};
