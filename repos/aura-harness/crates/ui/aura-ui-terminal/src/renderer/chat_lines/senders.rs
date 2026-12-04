//! Who each block of the chat is from, and which blocks open a group of
//! messages from one author, as a chat app groups them. The line cache
//! works it out as it walks the blocks ([`super::ChatLineCache::update`])
//! and heads each group's first block; the doc a front end draws reads
//! the same headers back, so both UIs group alike.
//!
//! - The user's messages and the user's channel posts are from the
//!   signed-in user's name, or [`YOU`] with nobody signed in.
//! - A post from an agent is from its author label (`RE36 ↩`), so any
//!   member's post is headed the same way.
//! - An inbox message folded into rows is from its sender's code, the
//!   part before the comma of `RE36, Reviewer`, else `Inbox`.
//! - The agent's replies, steps, diffs, shell runs and boot consoles are
//!   from the chat's agent.
//! - The harness's notices and errors are from nobody: they never open a
//!   group and never break one.
//!
//! A block opens a group, and so gets a header, when its author is not
//! the open group's, or when it comes more than [`GROUP_WINDOW_MS`]
//! after the group's last message.

use super::doc::is_rows;
use super::timeline::is_notice;
use crate::components::{Message, MessageRole};

/// What the user is called with nobody signed in.
pub(crate) const YOU: &str = "You";

/// What an inbox message with no sender is from.
const INBOX: &str = "Inbox";

/// The longest quiet, in milliseconds, after which a message from the
/// open group's author opens a group of its own. Slack's is about five
/// minutes; ten keeps an agent's turn under one header through the
/// usual tool run.
pub(crate) const GROUP_WINDOW_MS: u64 = 10 * 60 * 1000;

/// What the chat's two own authors are called in headers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Names {
    /// The chat's agent: the coordinator in its channel, else the agent
    pub(crate) agent: String,
    /// The signed-in user, or [`YOU`]
    pub(crate) user: String,
}

impl Default for Names {
    fn default() -> Self {
        Self {
            agent: "Agent".to_string(),
            user: YOU.to_string(),
        }
    }
}

impl Names {
    /// The chat's agent called `agent`, with nobody signed in.
    #[cfg(test)]
    pub(crate) fn agent(agent: &str) -> Self {
        Self {
            agent: agent.to_string(),
            ..Self::default()
        }
    }
}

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

/// Who the block of `members` is from; `None` for the harness's notices
/// and errors.
pub(super) fn sender_of(members: &[&Message], names: &Names) -> Option<Sender> {
    let message = members.first()?;
    if message.harness_notice().is_some() || members.iter().all(|m| is_notice(m)) {
        return None;
    }
    if let Some(author) = message.author() {
        return Some(match message.role() {
            MessageRole::User => (names.user.clone(), true),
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
        _ if is_rows(message) => Some((names.agent.clone(), false)),
        MessageRole::User => Some((names.user.clone(), true)),
        MessageRole::Assistant => Some((names.agent.clone(), false)),
        MessageRole::System => None,
    }
}

/// The blocks of a chat walked in order, each told whether it opens a
/// group.
pub(super) struct Senders<'a> {
    names: &'a Names,
    /// The open group's author, and when its last message was sent
    open: Option<(Sender, u64)>,
}

impl<'a> Senders<'a> {
    pub(super) const fn new(names: &'a Names) -> Self {
        Self { names, open: None }
    }

    /// The heading of the next block, of `members`, when it opens a group.
    pub(super) fn next(&mut self, members: &[&Message]) -> Option<Heading> {
        let sender = sender_of(members, self.names)?;
        let first_ms = members.first().map_or(0, |message| message.timestamp_ms());
        let last_ms = members.iter().map(|m| m.timestamp_ms()).max().unwrap_or(0);
        let goes_on = self.open.as_ref().is_some_and(|(open, since)| {
            *open == sender && first_ms.saturating_sub(*since) <= GROUP_WINDOW_MS
        });
        let since = (self.open.as_ref())
            .filter(|_| goes_on)
            .map_or(0, |(_, since)| *since);
        self.open = Some((sender.clone(), last_ms.max(since)));
        if goes_on {
            return None;
        }
        let (sender, user) = sender;
        Some(Heading {
            sender,
            at_ms: Some(first_ms).filter(|ms| *ms > 0),
            user,
        })
    }
}

#[cfg(test)]
mod tests;
