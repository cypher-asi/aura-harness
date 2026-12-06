//! The Dev app: what the team ships. Its one area, **Features**, is the
//! release feed: every change that landed on the repo's target branch,
//! newest first, each tagged by its kind (`docs/release-feed.md`).
//!
//! - Coming to Dev asks the session for the feed's first page
//!   (`UiEvent::ReleaseFeed`) unless it was read already; while it comes
//!   the page says it is loading, and a failure says why and that `r`
//!   asks again. Records stored while it is open come in live
//!   (`ReleaseFeedUpdate::Changed`) and take their place.
//! - Enter, Right or Tab move from the area into the feed, on its newest
//!   entry. Up and Down (`k`, `j`), Page Up and Page Down, Home and End
//!   pick an entry; nearing the last one read asks for the next older
//!   page. Enter or `c` copies the picked entry's merge commit, `r` reads
//!   the feed again, and Esc or Tab go back to the area.
//! - A click picks an entry, and the wheel over the feed moves the pick.

mod feed;
mod keys;

#[cfg(test)]
mod tests;

pub(crate) use feed::{feed_entry, kind_tag, landed_date, FeedStatus, ReleaseFeedState};

use super::shell::{ScreenFocus, ShellApp, ShellHover};
use super::App;
use crate::components::release_feed::{FeedBody, FeedList};
use aura_core_types::release_feed::ReleaseFeedQuery;
use aura_ui::events::{ReleaseFeedRequest, ReleaseFeedUpdate, UiEvent};

/// The areas of Dev, in the left panel's order.
pub(crate) const AREAS: &[&str] = &["Features"];

/// Entries from the last one read at which the next older page is asked.
const MORE_WITHIN: usize = 5;

/// What Features holds between frames.
#[derive(Debug, Default)]
pub(crate) struct DevState {
    /// The release feed read so far
    pub(crate) feed: ReleaseFeedState,
    /// The rows of the page scrolled off its top
    pub(crate) scroll: u16,
}

impl App {
    /// The entry picked on Features: the page's row while it has the keys.
    pub(crate) fn feed_picked(&self) -> Option<usize> {
        let screen = &self.shell.dev;
        (screen.focus == ScreenFocus::Page && !self.shell.feed.feed.records.is_empty())
            .then_some(screen.row)
    }

    /// The entry under the pointer on Features.
    fn feed_hovered(&self) -> Option<usize> {
        match self.shell.hover {
            Some(ShellHover::Row(index)) if self.shell.app == ShellApp::Dev => Some(index),
            _ => None,
        }
    }

    /// How many entries Features has read.
    pub(crate) fn feed_len(&self) -> usize {
        self.shell.feed.feed.records.len()
    }

    /// What Features shows.
    pub(crate) fn release_feed_body(&self) -> FeedBody {
        let feed = &self.shell.feed.feed;
        match &feed.status {
            FeedStatus::Idle | FeedStatus::Loading => FeedBody::Loading,
            FeedStatus::Failed(why) => FeedBody::Failed(format!("{why} · press r to try again")),
            FeedStatus::Loaded if feed.records.is_empty() => FeedBody::Empty,
            FeedStatus::Loaded => FeedBody::Entries(FeedList {
                entries: feed.records.iter().map(feed_entry).collect(),
                picked: self.feed_picked(),
                hovered: self.feed_hovered(),
                more: feed.more_line(),
            }),
        }
    }

    /// The rows of Features scrolled off its top, as last drawn.
    pub(crate) const fn feed_scroll(&self) -> u16 {
        self.shell.feed.scroll
    }

    /// Record the rows of Features scrolled off its top.
    pub(crate) fn set_feed_scroll(&mut self, top: u16) {
        self.shell.feed.scroll = top;
    }

    /// Dev came to the front: ask for the feed unless it was read.
    pub(crate) fn open_release_feed(&mut self) {
        if let Some(query) = self.shell.feed.feed.open() {
            self.ask_release_feed(query);
        }
    }

    /// Read the feed again from its newest record.
    pub(crate) fn reload_release_feed(&mut self) {
        let query = self.shell.feed.feed.reload();
        self.ask_release_feed(query);
        self.request_redraw();
    }

    fn ask_release_feed(&self, query: ReleaseFeedQuery) {
        if let Some(tx) = &self.link.event_tx {
            // A full or closed channel means no session to answer; the
            // page keeps saying it is loading, and `r` asks again.
            let _ = tx.try_send(UiEvent::ReleaseFeed(ReleaseFeedRequest::Page(query)));
        }
    }

    /// What the session said about the feed.
    pub(crate) fn release_feed_update(&mut self, update: ReleaseFeedUpdate) {
        self.shell.feed.feed.apply(update);
        let len = self.feed_len();
        let screen = &mut self.shell.dev;
        if len == 0 {
            screen.focus = ScreenFocus::List;
            screen.row = 0;
        } else {
            screen.row = screen.row.min(len - 1);
        }
        self.request_redraw();
    }

    /// Pick entry `index` and give the feed the keys; near the last entry
    /// read, ask for the next older page.
    pub(crate) fn pick_feed_entry(&mut self, index: usize) {
        let len = self.feed_len();
        if len == 0 {
            return;
        }
        let index = index.min(len - 1);
        self.shell.dev.row = index;
        self.shell.dev.focus = ScreenFocus::Page;
        if index + MORE_WITHIN >= len {
            if let Some(query) = self.shell.feed.feed.more() {
                self.ask_release_feed(query);
            }
        }
        self.request_redraw();
    }

    /// Copy the picked entry's merge commit.
    pub(crate) fn copy_feed_commit(&mut self) {
        let Some(record) = self
            .feed_picked()
            .and_then(|index| self.shell.feed.feed.records.get(index))
        else {
            return;
        };
        self.select.copy_pending_text = Some(record.merge_commit.clone());
        self.select.copy_label = Some("the merge commit".to_string());
        self.request_redraw();
    }
}
