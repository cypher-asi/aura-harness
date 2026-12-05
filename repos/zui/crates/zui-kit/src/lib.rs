//! zui-kit: the standard zui components, each in a folder of its own
//! (`repos/zui/docs/design.md`): `mod.rs` holds its props, state,
//! messages and update; `view.rs` its node tree; `style.rs` its default
//! rules; `tests.rs` its logic, tested with no renderer.
//!
//! [`theme::theme`] is the default theme: the kit's tokens and every
//! component's rules.

pub mod components;
pub mod theme;

pub use components::*;
