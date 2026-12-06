//! The mark a moved message keeps in the chat it left: its row stays,
//! greyed, with `↪ moved to #slug` under it, the slug a link to the
//! channel (`crate::app::chat_links::channel_link_url`).

use crate::app::App;
use crate::components::{Message, MessageRole};
use crate::events::MovedTo;
use chrono::{TimeZone, Utc};

/// `ms` since the epoch as a time, when it is one.
fn time_of(ms: u64) -> Option<chrono::DateTime<Utc>> {
    Utc.timestamp_millis_opt(i64::try_from(ms).ok()?).single()
}

/// How far the chat's time of a message may be from the time a move
/// names and still be that message.
const MATCH_WINDOW_MS: u64 = 10 * 60 * 1000;

impl App {
    /// Mark the chat's user message `text` sent at `at_ms` moved to `to`,
    /// or add a greyed user row reading `text` when it was never shown
    /// (a queued message) or no message matches.
    pub(in crate::app) fn mark_moved(&mut self, text: &str, at_ms: Option<u64>, to: MovedTo) {
        let found = at_ms.and_then(|at| self.moved_message(text, at));
        if let Some(message) = found.and_then(|at| self.messages.get_mut(at)) {
            message.set_moved(to);
        } else {
            let mut row = Message::new(MessageRole::User, text);
            if let Some(at) = at_ms.and_then(time_of) {
                row = row.with_timestamp(at);
            }
            row.set_moved(to);
            self.add_message(row);
        }
        self.ticks.redraw = true;
    }

    /// Where the unmarked user message reading `text` closest to `at_ms`
    /// is, within [`MATCH_WINDOW_MS`].
    fn moved_message(&self, text: &str, at_ms: u64) -> Option<usize> {
        (self.messages.iter().enumerate())
            .filter(|(_, message)| {
                message.role() == MessageRole::User
                    && message.author().is_none()
                    && message.moved().is_none()
                    && message.content().trim() == text.trim()
            })
            .map(|(at, message)| (message.timestamp_ms().abs_diff(at_ms), at))
            .filter(|(off, _)| *off <= MATCH_WINDOW_MS)
            .min()
            .map(|(_, at)| at)
    }

    /// Open the channel of an `aura-channel:` link, as its row in
    /// CHANNELS does.
    pub(in crate::app) fn open_channel_link(&mut self, id: &str) {
        if self.channels().iter().any(|channel| channel.id == id) {
            self.open_channel_by_id(id);
        } else {
            self.notifications.show(Some((
                "That channel is gone or archived".to_string(),
                crate::app::NotificationType::Warning,
            )));
        }
    }
}
