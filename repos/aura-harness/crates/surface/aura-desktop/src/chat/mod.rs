//! The chat panel drawn natively: its text laid out in pixels rather
//! than packed into the grid's cells (`docs/desktop-native-chat.md`).
//!
//! `AURA_DESKTOP_NATIVE_CHAT=1` turns it on: the terminal UI then leaves
//! the conversation's cells blank and hands it over as a doc
//! (`App::chat_view`), which [`ChatPainter`] paints. The input box,
//! menus and dialogs stay on the grid.

mod attach;
mod block;
mod code;
pub mod hits;
pub mod input;
pub mod layout;
mod look;
mod paint;
mod scroll;
pub mod select;
#[cfg(test)]
mod tests;
mod thumbs;

pub use look::ChatColors;
pub use paint::{ChatCanvas, ChatPainter};

/// Whether the native chat is on: `AURA_DESKTOP_NATIVE_CHAT` is `1`,
/// `true` or `on`.
pub fn enabled() -> bool {
    std::env::var("AURA_DESKTOP_NATIVE_CHAT")
        .is_ok_and(|value| matches!(value.trim(), "1" | "true" | "on"))
}

/// ` · 14:05`, when `at_ms` was sent, in local time.
fn time_of(at_ms: u64) -> Option<String> {
    let at = chrono::DateTime::from_timestamp_millis(i64::try_from(at_ms).ok()?)?;
    let local: chrono::DateTime<chrono::Local> = at.into();
    Some(format!(" \u{b7} {}", local.format("%H:%M")))
}
