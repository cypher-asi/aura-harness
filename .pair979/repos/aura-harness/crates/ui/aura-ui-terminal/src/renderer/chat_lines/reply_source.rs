//! What a reply to a block of the chat quotes (`aura_ui::reply`): the
//! block's sender, as its header names them, when it was sent, and its
//! words. Only a message has one: what the user sent (a post of theirs
//! included), the agent's reply, a member's post and an inbox message.
//! Steps, shell runs, diffs, boot consoles, plan cards and the harness's
//! notices and errors are no message to reply to.

use super::doc::is_rows;
use super::senders::{sender_of, Names};
use super::timeline::{block_runs, interleave_posts, post_message};
use super::ChatLineCache;
use crate::components::Message;
use crate::events::ChannelPostView;
use aura_ui::reply::ReplyTo;
use std::collections::VecDeque;

/// What a post that answers another adds to its author label.
const ANSWER_MARK: &str = " ↩";

impl ChatLineCache {
    /// The reply to block `key` of the chat made from `messages` and
    /// `posts`, as [`Self::chat_doc`] makes its blocks; `None` when it is
    /// no message, or not in the chat.
    pub(crate) fn reply_of(
        &self,
        key: u64,
        (messages, posts): (&VecDeque<Message>, &[ChannelPostView]),
    ) -> Option<ReplyTo> {
        if self.terminal {
            return None;
        }
        let history = self.history(messages);
        let post_messages: Vec<Message> = posts.iter().map(post_message).collect();
        let shown = interleave_posts(history, posts, &post_messages);
        let runs = block_runs(&shown);
        let run = runs
            .into_iter()
            .find(|run| (shown.get(run.start)).is_some_and(|m| m.version().0 == key))?;
        let [message] = shown.get(run)? else {
            return None;
        };
        reply_to(message, &self.names)
    }
}

/// The reply to `message`, read as the chat's header reads it.
fn reply_to(message: &Message, names: &Names) -> Option<ReplyTo> {
    if is_rows(message) {
        return None;
    }
    let (author, _) = sender_of(&[message], names)?;
    let author = author.strip_suffix(ANSWER_MARK).unwrap_or(&author);
    let text = match aura_ui::inbox::parts(message.content()) {
        Some(parts) if !parts.body.is_empty() => parts.body,
        Some(parts) => parts.subject,
        None => message.content(),
    };
    if aura_ui::reply::body(text).trim().is_empty() {
        return None;
    }
    Some(ReplyTo::new(
        author,
        utc_minute(message.timestamp_ms()),
        text,
    ))
}

/// `ms` as `YYYY-MM-DD HH:MM UTC`; `None` when it is not known.
fn utc_minute(ms: u64) -> Option<String> {
    let ms = i64::try_from(ms).ok().filter(|ms| *ms > 0)?;
    let at = chrono::DateTime::from_timestamp_millis(ms)?;
    Some(at.format("%Y-%m-%d %H:%M UTC").to_string())
}
