//! `aura-mobile`: the AURA phone app. It shows the channels a desktop
//! shares through aura-api's device relay (`aura-ui-relay`;
//! `docs/native-app.md`), their timelines, and the tool calls waiting
//! for approval, and sends a channel's coordinator messages, approval
//! answers and stops.
//!
//! Layer: surface
//!
//! The app is the same on every host: [`App`] holds the state, takes
//! taps, text and scrolls, and lays its zui views out
//! ([`App::render`]) into a frame any zui renderer draws; the phone's is
//! `aura-ui-wgpu`. The iPhone's UIKit host (`platforms/ios`) and the
//! preview window (`aura-mobile-preview`) drive it. The network runs on
//! a thread of its own (`worker`), so a frame never waits for it.

mod app;
mod demo;
mod keys;
mod store;
mod view;
mod worker;
mod zos;

#[cfg(test)]
mod tests;

pub use app::{App, Control, ControlKind, Options, Screen};
pub use keys::Field;
pub use store::{decode, encode, MemoryStore, SessionStore};
pub use view::{theme, BACKGROUND};
pub use zos::Session;

/// aura-api's origin when the host names none: where
/// `repos/aura-api/README.md` deploys it, as the desktop defaults to
/// (`aura_config::aura_api_env`).
pub const DEFAULT_API: &str = "https://aura-api.onrender.com";

// `workspace-hack` is here only to unify dependency features
// (cargo-hakari); no code names it.
use workspace_hack as _;
