//! Bringing a message the user just sent to the top of the chat.
//!
//! Sending ([`App::pin_sent_message`]) holds the message's block at the
//! top of the body, its gap above it on the first row as a HISTORY jump
//! puts a block and as the chat's first block sits scrolled to the top,
//! and the reply streams in below it with the view still. When the
//! conversation is too short for the message to reach the top, blank
//! rows are kept after its end, as many as it needs and no more. A
//! message that waits for a busy agent, or a post routed to channel
//! members, is held once its block shows.
//!
//! Once the reply runs past the bottom (its end and the gap under it
//! below the body's last row with the message held), the chat follows
//! its end instead, the gap under the last line as always: the view
//! moves on by only the rows that ran over. The message is still known
//! ([`App::sent_message`]) so the front end, which measures in its own
//! pixels, can make that switch where its reply runs over.
//!
//! The hold ends when the user scrolls (any change to the offset this
//! module did not make: the wheel, keys, the scrollbar, the front end's
//! glide, a jump) or the chat on screen changes; End drops the blank rows
//! with it, so the end sits on the input's margin. Otherwise the blank
//! rows stay where they are, wherever the user scrolls, and only shrink
//! as what comes in fills them: the chat's end never moves under the
//! view, so the user scrolls back down as far as they scrolled up, to the
//! message with the blank under it, and the view stays still while the
//! reply fills it. With nothing sent the chat scrolls as it always did
//! ([`App::sync_chat_scroll`]).

use super::App;

#[cfg(test)]
mod tests;

/// Which message is held at the top.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Hold {
    #[default]
    Off,
    /// Sent and not shown yet: the newest of the user's blocks before
    /// the send, so the next one is the message
    Waiting(Option<u64>),
    /// The sent message's block, kept at the top
    On(u64),
    /// The sent message's block, its reply run past the bottom: the chat
    /// follows its end
    Followed(u64),
}

/// The message just sent, held at the top, and the blank rows kept
/// under the end for it.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct SentTop {
    hold: Hold,
    /// Blank rows kept after the conversation's end
    pad: usize,
    /// The scroll offset the last fit left, so a change is the user's
    offset: usize,
}

/// How the chat's rows fall this frame, for [`App::fit_chat_scroll`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct ChatFit {
    /// Rows of the conversation up to its end
    pub(crate) content: usize,
    /// Rows the body shows
    pub(crate) height: usize,
    /// Whether every row moved (the width changed)
    pub(crate) reflowed: bool,
    /// Blank rows between two blocks
    pub(crate) gap: usize,
}

impl App {
    /// Hold the message being sent at the top of the chat once its block
    /// shows. The TERMINAL tab's commands are not held.
    pub(crate) fn pin_sent_message(&mut self) {
        if self.terminal_mode {
            return;
        }
        let before = self.chat.chat_lines.last_user_block();
        self.chat.sent.hold = Hold::Waiting(before);
        self.chat.sent.offset = self.scroll_offset;
    }

    /// Fit the chat's scroll to `fit`, holding a message just sent at the
    /// top (see the module docs). Returns the chat's rows, the blank ones
    /// after its end included, and the first row on screen.
    pub(crate) fn fit_chat_scroll(&mut self, fit: ChatFit) -> (usize, usize) {
        if self.scroll_offset != self.chat.sent.offset {
            self.chat.sent.hold = Hold::Off;
        }
        if self.terminal_mode {
            self.chat.sent.hold = Hold::Off;
        }
        self.find_sent_block();
        let (total, start) = match self.held_top(fit.gap) {
            Some(top) if top + fit.height >= fit.content => self.hold_at(top, fit),
            Some(_) => self.follow_reply(fit),
            None => self.let_go(fit),
        };
        self.chat.sent.offset = self.scroll_offset;
        (total, start)
    }

    /// Whether the chat stays where the grid put it rather than follow
    /// its end: a message sent is held at the top, or blank rows kept for
    /// one are still on screen.
    #[must_use]
    pub(crate) fn chat_held(&self) -> bool {
        matches!(self.chat.sent.hold, Hold::On(_)) || self.chat.sent.pad > 0
    }

    /// The message just sent while it heads the view or the chat follows
    /// its reply, until the user scrolls away from it.
    #[must_use]
    pub(crate) const fn sent_message(&self) -> Option<u64> {
        match self.chat.sent.hold {
            Hold::On(key) | Hold::Followed(key) => Some(key),
            Hold::Off | Hold::Waiting(_) => None,
        }
    }

    /// Stop holding a message at the top, as a jump moves the chat.
    pub(crate) fn drop_sent_hold(&mut self) {
        self.chat.sent.hold = Hold::Off;
    }

    /// Forget the hold and the blank rows, as another chat comes on
    /// screen; returns the blank rows there were.
    pub(super) fn take_sent_pad(&mut self) -> usize {
        std::mem::take(&mut self.chat.sent).pad
    }

    /// Forget the hold and the blank rows, as the chat is scrolled to its
    /// end: its last row goes on the body's last.
    pub(super) fn forget_sent_top(&mut self) {
        self.chat.sent = SentTop::default();
    }

    /// While waiting, hold the user's newest block once it is not the one
    /// that was newest at the send.
    fn find_sent_block(&mut self) {
        let Hold::Waiting(before) = self.chat.sent.hold else {
            return;
        };
        if let Some(newest) = self.chat.chat_lines.last_user_block() {
            if Some(newest) != before {
                self.chat.sent.hold = Hold::On(newest);
            }
        }
    }

    /// The row the held block's gap is on, which goes to the body's top;
    /// a block no longer shown ends the hold.
    fn held_top(&mut self, gap: usize) -> Option<usize> {
        let Hold::On(key) = self.chat.sent.hold else {
            return None;
        };
        let found = self.chat.chat_lines.row_of(key, gap);
        if found.is_none() {
            self.chat.sent.hold = Hold::Off;
        }
        found.map(|(row, _)| row.saturating_sub(gap))
    }

    /// Scroll so row `top` is the body's first, with the blank rows after
    /// the end that takes.
    fn hold_at(&mut self, top: usize, fit: ChatFit) -> (usize, usize) {
        let pad = (top + fit.height).saturating_sub(fit.content);
        let total = fit.content + pad;
        self.chat.sent.pad = pad;
        self.scroll_offset = total.saturating_sub(fit.height + top);
        self.chat.line_count = total;
        (total, top)
    }

    /// The reply ran past the bottom: follow the chat's end from now on,
    /// with no blank rows after it.
    fn follow_reply(&mut self, fit: ChatFit) -> (usize, usize) {
        if let Hold::On(key) = self.chat.sent.hold {
            self.chat.sent.hold = Hold::Followed(key);
        }
        self.chat.sent.pad = 0;
        self.scroll_offset = 0;
        let start = self.sync_chat_scroll(fit.content, fit.height, fit.reflowed);
        (fit.content, start)
    }

    /// Scroll as the chat always does, keeping the blank rows that are
    /// not filled yet: the chat ends where it did, whatever came in.
    fn let_go(&mut self, fit: ChatFit) -> (usize, usize) {
        let end = self.chat.line_count;
        let sent = &mut self.chat.sent;
        sent.pad = if fit.reflowed || self.terminal_mode {
            0
        } else {
            sent.pad.min(end.saturating_sub(fit.content))
        };
        let total = fit.content + sent.pad;
        let start = self.sync_chat_scroll(total, fit.height, fit.reflowed);
        (total, start)
    }
}
