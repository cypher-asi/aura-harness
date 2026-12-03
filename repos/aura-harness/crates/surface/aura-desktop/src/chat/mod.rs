//! The chat panel drawn natively: its text laid out in pixels rather
//! than packed into the grid's cells (`docs/desktop-native-chat.md`).
//!
//! On by default; `AURA_DESKTOP_NATIVE_CHAT=0` turns it off for this
//! release. The terminal UI then leaves the conversation's cells and the
//! input's text blank and hands them over (`App::chat_view`,
//! `App::hosted_input`), which [`ChatPainter`] paints. The input is
//! handed over and painted whenever the chat is hosted, a conversation on
//! screen or not: an empty, loading or welcome chat and the TERMINAL
//! tab's prompt take an input method as a conversation's input does
//! (decision 25). The input box's frame and buttons, menus and dialogs
//! stay on the grid.

mod attach;
mod block;
mod code;
mod fold;
pub mod hits;
pub mod input;
mod kept;
pub mod layout;
mod look;
mod paint;
mod pixels;
mod scroll;
pub mod select;
#[cfg(test)]
mod tests;
mod thumbs;

pub use look::ChatColors;
pub use paint::{ChatCanvas, ChatPainter};

#[cfg(test)]
#[test]
fn the_native_chat_is_on_unless_turned_off() {
    for (value, on) in [
        (None, true),
        (Some("1"), true),
        (Some("0"), false),
        (Some(" off"), false),
        (Some("false"), false),
    ] {
        assert_eq!(on_unless_off(value), on, "{value:?}");
    }
}

/// Whether the native chat is on: unless `AURA_DESKTOP_NATIVE_CHAT` is
/// `0`, `false` or `off`.
pub fn enabled() -> bool {
    on_unless_off(std::env::var("AURA_DESKTOP_NATIVE_CHAT").ok().as_deref())
}

/// Whether a switch set to `value` (`None`: not set) is on.
fn on_unless_off(value: Option<&str>) -> bool {
    value.is_none_or(|value| !matches!(value.trim(), "0" | "false" | "off"))
}

/// ` · 14:05`, when `at_ms` was sent, in local time.
fn time_of(at_ms: u64) -> Option<String> {
    let at = chrono::DateTime::from_timestamp_millis(i64::try_from(at_ms).ok()?)?;
    let local: chrono::DateTime<chrono::Local> = at.into();
    Some(format!(" \u{b7} {}", local.format("%H:%M")))
}
