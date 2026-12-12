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
mod chevron;
pub mod code;
#[cfg(test)]
mod code_look_tests;
#[cfg(test)]
mod flash_tests;
mod fold;
#[cfg(test)]
mod footer_gap_tests;
#[cfg(test)]
mod golden_tests;
mod header;
pub mod hits;
mod hover;
mod inbox;
mod inline_code;
pub mod input;
mod kept;
pub mod layout;
mod look;
mod notice;
mod paint;
mod pixels;
mod plan_card;
mod rims;
#[cfg(test)]
mod row_toggle_tests;
mod scroll;
pub mod select;
#[cfg(test)]
mod selection_ink_tests;
mod table;
#[cfg(test)]
mod tests;
mod thumbs;

pub use look::ChatColors;
pub use paint::{BodyEdge, ChatCanvas, ChatPainter};
pub use rims::GridCells;
