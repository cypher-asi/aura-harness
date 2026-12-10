//! Moving work the user sent to the wrong channel: a queued message, a
//! sent one whose turn isn't running, or a to-do, picked from "Send to
//! channel" in its right-click menu
//! ([`UiEvent::SendToChannel`](super::UiEvent::SendToChannel)).
//!
//! A move is not a copy: the item leaves where it was and is delivered
//! in the chosen channel as if the user had sent it there. The source
//! keeps a greyed row marked "moved to #slug" ([`MovedTo`]), so nothing
//! silently disappears.

use serde::{Deserialize, Serialize};

/// What the user asked to move, and where.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChannelMove {
    /// Agent whose queue, chat or list holds the item (hex id)
    pub agent_id: String,
    /// The channel it goes to
    pub channel_id: String,
    pub item: MoveItem,
}

/// One item that moves.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MoveItem {
    /// A message waiting in the agent's queue, by its id there
    Queued { id: u64 },
    /// A message the user sent, whose turn isn't running: its text, and
    /// when the chat shows it was sent (ms since the epoch)
    Sent { text: String, at_ms: u64 },
    /// A to-do on the agent's list, by its id there, with its own text
    Todo { todo_id: String, text: String },
}

/// Where a moved item went: the mark its row keeps in the source chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovedTo {
    /// The channel's id, which its link opens
    pub channel_id: String,
    /// The channel's slug, as the mark reads it (`#release`)
    pub slug: String,
}

/// What follows a to-do's text once it moved to another channel, before
/// the channel's slug: ` (moved to #release)`.
pub const MOVED_TO: &str = " (moved to #";

/// The text of a to-do `content` once moved to channel `slug`, which
/// [`moved_slug`] reads back.
#[must_use]
pub fn moved_content(content: &str, slug: &str) -> String {
    format!("{content}{MOVED_TO}{slug})")
}

/// The slug a to-do's text says it moved to, if it does.
#[must_use]
pub fn moved_slug(content: &str) -> Option<&str> {
    let at = content.rfind(MOVED_TO)?;
    let rest = content.get(at + MOVED_TO.len()..)?;
    rest.strip_suffix(')').filter(|slug| !slug.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moved_contents_slug_reads_back() {
        let text = moved_content("Fix the parser", "release");
        assert_eq!(text, "Fix the parser (moved to #release)");
        assert_eq!(moved_slug(&text), Some("release"));
        assert_eq!(moved_slug("Fix the parser"), None);
        assert_eq!(moved_slug("Fix (moved to #)"), None);
    }
}
