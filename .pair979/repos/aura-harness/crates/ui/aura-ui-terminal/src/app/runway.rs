//! The blank runway at the chat's end.
//!
//! The chat's body runs right down to the line over the input or the
//! to-do drawer: no margin is kept there. Instead the conversation ends
//! with blank rows that are part of what scrolls, the runway, so scrolled
//! to the end a large gap shows under the last line and scrolled up the
//! text runs on down to the line.
//!
//! The runway is the larger of [`RUNWAY_SHARE`] of the body's rows and
//! what the user's latest message needs to head the view, its gap above
//! it on the body's first row as the chat's first block sits scrolled to
//! the top. Scrolled to the end, then, the latest message heads the view
//! whenever its exchange is short enough, and sending a message is just
//! scrolling to the end ([`App::pin_sent_message`]): the message comes to
//! the top on the frame its block shows, even after waiting for a busy
//! agent.
//!
//! The reply streams in below it into the runway, which shrinks row for
//! row as the reply grows, so the chat's length and the view stay still.
//! Once the reply's end reaches the runway's share of the body, the
//! runway stays that size and the chat grows; following the end keeps
//! the end there, moved on by only the rows that came in. The two meet
//! on the same row, so nothing jumps. Scrolled up, the view stays where
//! the user put it ([`App::sync_chat_scroll`]).
//!
//! The TERMINAL tab keeps no runway: its output runs down to its prompt.
//! A merge's run output over the chat (a merge of QUEUE in full, and the
//! merge runner's panel) ends on the least runway, [`least_runway`], so
//! following it the newest line sits as far above the bottom as the
//! chat's does.

use super::App;
use crate::view::chat::RUNWAY_SHARE;

#[cfg(test)]
mod tests;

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

/// The fewest blank rows a view `height` rows tall ends on: its
/// [`RUNWAY_SHARE`]. The merge panels' run output ends on just this
/// (`renderer::detail::source`), the chat on at least this.
pub(crate) const fn least_runway(height: usize) -> usize {
    height / RUNWAY_SHARE
}

/// The runway's rows under a conversation `content` rows long shown
/// `height` at a time, the user's latest message's gap on row `latest`
/// when there is one: at least [`RUNWAY_SHARE`] of the body, and as many
/// as put that row on the body's first at the end.
pub(crate) const fn runway_rows(content: usize, height: usize, latest: Option<usize>) -> usize {
    let least = least_runway(height);
    let to_top = match latest {
        Some(top) => (top + height).saturating_sub(content),
        None => 0,
    };
    if to_top > least {
        to_top
    } else {
        least
    }
}

impl App {
    /// Bring the message being sent to the top of the chat: scroll to
    /// the end, where the runway puts the latest message at the top once
    /// its block shows. The TERMINAL tab's commands follow its end as
    /// they always do.
    pub(crate) fn pin_sent_message(&mut self) {
        if !self.terminal_mode {
            self.scroll_chat_to_bottom();
        }
    }

    /// The runway's rows under the chat this frame (see the module docs);
    /// none on the TERMINAL tab.
    pub(crate) fn chat_runway(&self, fit: ChatFit) -> usize {
        if self.terminal_mode {
            return 0;
        }
        let lines = &self.chat.chat_lines;
        let latest = (lines.last_user_block())
            .and_then(|key| lines.row_of(key, fit.gap))
            .map(|(row, _)| row.saturating_sub(fit.gap));
        runway_rows(fit.content, fit.height, latest)
    }

    /// Fit the chat's scroll to `fit` with the runway under its end.
    /// Returns the chat's rows, the runway's included, and the first row
    /// on screen.
    pub(crate) fn fit_chat_scroll(&mut self, fit: ChatFit) -> (usize, usize) {
        let total = fit.content + self.chat_runway(fit);
        let start = self.sync_chat_scroll(total, fit.height, fit.reflowed);
        (total, start)
    }
}
