//! textcat's past sidekick chats, imported once as read-only transcripts
//! (`chats.sqlite3` held the only copy). They aren't made into live
//! agents: their tool calls and attachments can't be replayed. A note's
//! roster shows them as "from textcat".

use crate::path::NoteRef;
use serde::{Deserialize, Serialize};

/// Who said a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    /// The user
    User,
    /// The assistant
    Assistant,
}

/// One turn of an imported chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchivedTurn {
    /// Who said it
    pub role: ChatRole,
    /// What was said
    pub text: String,
    /// The name of a file attached to it (its content wasn't kept)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attached_name: Option<String>,
    /// The tools it called, as textcat stored them (JSON text)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<String>,
}

/// A chat imported from textcat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchivedChat {
    /// textcat's id for it
    pub id: String,
    /// The note it belongs to
    pub note: NoteRef,
    /// Its title
    pub title: String,
    /// The model it used
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Its turns, in order
    pub turns: Vec<ArchivedTurn>,
}

impl ArchivedChat {
    /// Whether `id` can key a chat: non-empty, at most 128 bytes, no
    /// control characters.
    #[must_use]
    pub fn valid_id(id: &str) -> bool {
        !id.is_empty() && id.len() <= 128 && !id.chars().any(char::is_control)
    }
}
