//! The chat panel drawn natively: its text laid out in pixels rather
//! than packed into the grid's cells (`docs/desktop-native-chat.md`).
//!
//! The window always draws the chat. The terminal UI leaves the
//! conversation's cells and the input's text blank and hands them over
//! (`App::chat_view`, `App::hosted_input`), which [`ChatPainter`] paints.
//! The input is handed over and painted in every state of the chat, a
//! conversation on screen or not: an empty, loading or welcome chat and
//! the TERMINAL tab's prompt take an input method as a conversation's
//! input does (decision 26). The input box's frame and buttons, menus
//! and dialogs stay on the grid.

mod attach;
mod block;
mod code;
mod fold;
pub mod hits;
mod hover;
pub mod input;
mod kept;
pub mod layout;
mod look;
mod paint;
mod pixels;
mod plan_card;
mod rims;
mod scroll;
pub mod select;
#[cfg(test)]
mod tests;
mod thumbs;

pub use look::ChatColors;
pub use paint::{BodyEdge, ChatCanvas, ChatPainter};
pub use rims::GridCells;

/// ` · 14:05`, when `at_ms` was sent, in local time.
fn time_of(at_ms: u64) -> Option<String> {
    let at = chrono::DateTime::from_timestamp_millis(i64::try_from(at_ms).ok()?)?;
    let local: chrono::DateTime<chrono::Local> = at.into();
    Some(format!(" \u{b7} {}", local.format("%H:%M")))
}
