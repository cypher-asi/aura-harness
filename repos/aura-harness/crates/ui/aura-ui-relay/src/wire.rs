//! The relay's wire types: a desktop's [`DeviceState`] and the
//! [`Command`]s a phone leaves for it.

use serde::{Deserialize, Serialize};

/// The wire's version; a reader shows a state of a newer one as it can.
pub const PROTOCOL: u32 = 1;

/// Most timeline entries a channel carries, the newest.
pub const MAX_MESSAGES: usize = 40;

/// Longest text of one entry, or of the reply being written; longer text
/// keeps its start (or, for the reply, its end) and is marked cut.
pub const MAX_TEXT_BYTES: usize = 4096;

/// What a desktop publishes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceState {
    /// [`PROTOCOL`] of the writer
    pub protocol: u32,
    /// What the phone calls this desktop, such as `AURA on studio`
    pub name: String,
    /// When it was published (ms since the epoch); a phone shows a
    /// desktop that stopped publishing as offline
    pub published_ms: u64,
    /// Its channels, in the order the desktop lists them
    #[serde(default)]
    pub channels: Vec<Channel>,
}

/// One channel: its coordinator's chat and posts, as one timeline.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    /// Channel id; commands name the channel by it
    pub id: String,
    /// Short unique name, such as `release`
    pub slug: String,
    pub title: String,
    /// Whether its coordinator is in a turn
    #[serde(default)]
    pub busy: bool,
    /// The newest [`MAX_MESSAGES`] entries, oldest first
    #[serde(default)]
    pub messages: Vec<Message>,
    /// The reply the coordinator is writing, empty when none
    #[serde(default)]
    pub streaming: String,
    /// Tool calls waiting for the user's answer
    #[serde(default)]
    pub approvals: Vec<Approval>,
}

/// One entry of a channel's timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub author: Author,
    pub text: String,
    /// When it was sent (ms since the epoch), when known
    #[serde(default)]
    pub at_ms: Option<u64>,
}

/// Who wrote an entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Author {
    /// The signed-in user, from any device
    User,
    /// The channel's coordinator
    Coordinator,
    /// Another agent, by name (its code, such as `RUS773`, when unnamed)
    Agent { name: String },
    /// A tool the coordinator called; the text is the tool's name
    Tool { name: String },
    /// The harness itself: a notice, a digest
    Harness,
}

/// A tool call waiting for the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    /// Request id, sent back in [`Command::Approve`] or [`Command::Deny`]
    pub id: String,
    pub tool: String,
    /// What it will do
    pub description: String,
}

/// What a phone asks of a desktop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    /// Send `text` to the channel's coordinator, as typed on the desktop
    Send { channel: String, text: String },
    /// Allow a waiting tool call
    Approve { request: String },
    /// Refuse a waiting tool call
    Deny { request: String },
    /// Stop the turn of the channel's coordinator
    Stop { channel: String },
}

/// `text` cut to at most [`MAX_TEXT_BYTES`] on a character boundary,
/// keeping its start; cut text ends with `…`.
#[must_use]
pub fn clip_start(text: &str) -> String {
    if text.len() <= MAX_TEXT_BYTES {
        return text.to_string();
    }
    let mut end = MAX_TEXT_BYTES - '…'.len_utf8();
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

/// `text` cut to at most [`MAX_TEXT_BYTES`] on a character boundary,
/// keeping its end; cut text starts with `…`.
#[must_use]
pub fn clip_end(text: &str) -> String {
    if text.len() <= MAX_TEXT_BYTES {
        return text.to_string();
    }
    let mut start = text.len() - (MAX_TEXT_BYTES - '…'.len_utf8());
    while !text.is_char_boundary(start) {
        start += 1;
    }
    format!("…{}", &text[start..])
}
