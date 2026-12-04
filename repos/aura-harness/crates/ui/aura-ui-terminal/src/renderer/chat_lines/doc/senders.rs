//! Who each block of the doc is from, and which blocks open a group of
//! messages from one sender, as a chat app groups them.
//!
//! - The user's messages and the user's channel posts are from `You`.
//! - An agent's channel post is from its author label (`RE36 ↩`).
//! - An inbox message folded into rows is from its sender's code, the
//!   part before the comma of `RE36, Reviewer`, else `Inbox`.
//! - The agent's replies, steps, diffs, shell runs and boot consoles are
//!   from the chat's agent.
//! - The harness's notices and errors are from nobody: they never open a
//!   group and never break one.
//!
//! A block opens a group, and so gets a header, when its sender is not
//! the one who opened the last group. There is no time window: an
//! agent's turn can run for many minutes, and a header repeated in the
//! middle of it would be noise.

use super::is_rows;
use crate::components::{Message, MessageRole};
use crate::renderer::chat_lines::timeline::is_notice;
use std::hash::{Hash, Hasher};

/// Who the user is called in the chat.
pub(crate) const YOU: &str = "You";

/// What an inbox message with no sender is from.
const INBOX: &str = "Inbox";

/// The header over a block that opens a group.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Heading {
    /// Who sent it, as the header names them
    pub(crate) sender: String,
    /// When its first message was sent, in Unix milliseconds
    pub(crate) at_ms: Option<u64>,
    /// It is from the user
    pub(crate) user: bool,
}

/// Who a block is from: their name and whether it is the user.
type Sender = (String, bool);

/// Who the block of `members` is from, `agent` naming the chat's agent;
/// `None` for the harness's notices and errors.
pub(super) fn sender_of(members: &[&Message], agent: &str) -> Option<Sender> {
    let message = members.first()?;
    if message.harness_notice().is_some() || members.iter().all(|m| is_notice(m)) {
        return None;
    }
    if let Some(author) = message.author() {
        return Some(match message.role() {
            MessageRole::User => (YOU.to_string(), true),
            _ => (author.to_string(), false),
        });
    }
    if message.inbox_fold().is_some() {
        let code = aura_ui::inbox::sender(message.content())
            .and_then(|from| from.split(',').next())
            .map(str::trim)
            .filter(|code| !code.is_empty());
        return Some((code.unwrap_or(INBOX).to_string(), false));
    }
    match message.role() {
        _ if is_rows(message) => Some((agent.to_string(), false)),
        MessageRole::User => Some((YOU.to_string(), true)),
        MessageRole::Assistant => Some((agent.to_string(), false)),
        MessageRole::System => None,
    }
}

/// The blocks of a chat walked in order, each told whether it opens a
/// group.
pub(super) struct Senders<'a> {
    /// The chat's agent, as headers name it
    agent: &'a str,
    /// Who opened the last group
    last: Option<Sender>,
}

impl<'a> Senders<'a> {
    pub(super) const fn new(agent: &'a str) -> Self {
        Self { agent, last: None }
    }

    /// The heading of the next block, of `members`, when it opens a group.
    pub(super) fn next(&mut self, members: &[&Message]) -> Option<Heading> {
        let sender = sender_of(members, self.agent)?;
        if self.last.as_ref() == Some(&sender) {
            return None;
        }
        self.last = Some(sender.clone());
        let at_ms = members
            .first()
            .map(|message| message.timestamp_ms())
            .filter(|ms| *ms > 0);
        let (sender, user) = sender;
        Some(Heading {
            sender,
            at_ms,
            user,
        })
    }
}

/// The revision of a block whose source is at `revision` and which is
/// headed by `heading`: a header that appears, goes or changes moves it,
/// so a front end that keeps blocks by revision never shows a stale one.
pub(super) fn revision_with(revision: u64, heading: Option<&Heading>) -> u64 {
    let Some(heading) = heading else {
        return revision;
    };
    let mut hasher = std::hash::DefaultHasher::new();
    (revision, heading).hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests;
