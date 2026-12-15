//! The marks of messages the user moved to another channel
//! ([`ChannelCommand::Moved`](aura_ui::events::ChannelCommand::Moved)),
//! put back in a chat rebuilt from its record.
//!
//! A queued message the chat never showed comes back as a greyed user row
//! of its own, placed by when it moved. A sent message is in the record
//! already: its mark finds it by its text and the time the chat showed it
//! sent, which differs a little from the record's, so the closest user
//! message with that text within [`MATCH_WINDOW_MS`] takes it. One no
//! message matches (cut from the history shown, say) comes back as a row
//! of its own, so a move never silently disappears.

use aura_ui::events::{MessageData, MessageRole, MovedTo};

/// How far a sent message's time in the record may be from the time the
/// chat showed it sent and still take its mark.
pub(super) const MATCH_WINDOW_MS: u64 = 10 * 60 * 1000;

/// A sent message the user moved: its text, where it went, and when the
/// chat showed it sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MovedMark {
    pub text: String,
    pub to: MovedTo,
    pub sent_at_ms: u64,
}

/// The greyed user row of a message that moved without being shown,
/// reading `text`, at `at_ms`.
pub(super) fn moved_row(text: String, to: MovedTo, at_ms: u64) -> MessageData {
    MessageData {
        timestamp_ms: Some(at_ms),
        moved: Some(to),
        ..MessageData::new(MessageRole::User, text)
    }
}

/// Put each of `marks` on its message of `chat`, or in a row of its own
/// by time when none matches.
pub(crate) fn apply_marks(chat: &mut Vec<MessageData>, marks: Vec<MovedMark>) {
    for mark in marks {
        if let Some(at) = matching(chat, &mark) {
            if let Some(message) = chat.get_mut(at) {
                message.moved = Some(mark.to);
            }
            continue;
        }
        let at = (chat.iter())
            .position(|message| message.timestamp_ms.is_some_and(|t| t > mark.sent_at_ms))
            .unwrap_or(chat.len());
        chat.insert(at, moved_row(mark.text, mark.to, mark.sent_at_ms));
    }
}

/// The index of the unmarked user message of `chat` reading `mark`'s
/// text whose time is closest to it, within [`MATCH_WINDOW_MS`].
fn matching(chat: &[MessageData], mark: &MovedMark) -> Option<usize> {
    let text = mark.text.trim();
    (chat.iter().enumerate())
        .filter(|(_, message)| {
            message.role == MessageRole::User
                && message.moved.is_none()
                && message.content.trim() == text
        })
        .filter_map(|(at, message)| {
            let off = message.timestamp_ms?.abs_diff(mark.sent_at_ms);
            (off <= MATCH_WINDOW_MS).then_some((off, at))
        })
        .min()
        .map(|(_, at)| at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str, ms: u64) -> MessageData {
        MessageData {
            timestamp_ms: Some(ms),
            ..MessageData::new(MessageRole::User, text)
        }
    }

    fn to() -> MovedTo {
        MovedTo {
            channel_id: "c2".into(),
            slug: "release".into(),
        }
    }

    fn mark(text: &str, sent_at_ms: u64) -> MovedMark {
        MovedMark {
            text: text.into(),
            to: to(),
            sent_at_ms,
        }
    }

    #[test]
    fn a_mark_takes_the_closest_message_with_its_text() {
        let mut chat = vec![said("ship it", 1_000), said("ship it", 90_000)];
        apply_marks(&mut chat, vec![mark("ship it", 80_000)]);
        assert_eq!(chat[0].moved, None);
        assert_eq!(chat[1].moved, Some(to()));
        assert_eq!(chat.len(), 2);
    }

    #[test]
    fn a_mark_no_message_matches_comes_back_as_its_own_row_by_time() {
        let far = MATCH_WINDOW_MS + 5_000;
        let mut chat = vec![said("ship it", 1_000), said("later", far + 10_000)];
        apply_marks(&mut chat, vec![mark("ship it", far + 2_000)]);
        let rows: Vec<(&str, bool)> = (chat.iter())
            .map(|m| (m.content.as_str(), m.moved.is_some()))
            .collect();
        assert_eq!(
            rows,
            [("ship it", false), ("ship it", true), ("later", false)]
        );
    }
}
