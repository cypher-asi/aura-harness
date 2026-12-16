//! The open channel's HISTORY side tab: every message the user sent in
//! the channel, each one a jump back to it in the chat, and every merge
//! that landed in its queue, each one opening the entry (see `merges`),
//! newest first.
//!
//! The items are the open channel's posts by the user, read from the
//! posts the chat shows, the messages the user typed to the coordinator,
//! read from its chat (see `typed`), and the user's `/plan` requests,
//! kept apart from the chat's posts (see `plan`). A message longer than
//! [`POST_SUMMARY_MIN_CHARS`] shows the one-line summary the session
//! sends for it ([`App::set_post_summaries`]), else it is cut at a word.
//!
//! The items are listed under the day each was sent on, a heading that
//! folds the day (see `renderer::day_heading`). Each item takes
//! [`HISTORY_ROWS`] rows and each heading one. The wheel scrolls the list. A
//! click on a heading folds or opens its day; a click on an item jumps
//! the chat to the message
//! ([`App::request_chat_jump`]), going back from a member's chat to the
//! channel's first, or for a `/plan` request opening its planner's chat.
//!
//! [`POST_SUMMARY_MIN_CHARS`]: crate::events::POST_SUMMARY_MIN_CHARS

use super::folds::DayList;
use crate::app::days::{self, day_of, day_rows, row_of_item, DayRow};
use crate::app::wheel_views::WheelList;
use crate::app::{contains, App};
use crate::events::{ChannelPostAuthor, ChannelPostView};
use ratatui::layout::Rect;
use std::collections::HashMap;
use typed::{merge_newest_first, typed_items};

mod merges;
pub(crate) use merges::LandedMerge;
mod plan;
#[cfg(test)]
pub(crate) use plan::PLANNER_GONE;
mod typed;

/// Rows each item takes: the message, then when it was sent. A day's
/// heading takes one, with the day's first item right under it.
pub(crate) const HISTORY_ROWS: usize = 2;

/// Where the HISTORY tab is, and the summaries it shows.
#[derive(Debug, Default)]
pub(crate) struct HistoryState {
    /// Highlighted item, counted from the newest
    selected: usize,
    /// First row on screen, a day heading or an item
    scroll: usize,
    /// Where the items' rows were drawn this frame
    rows_area: Option<Rect>,
    /// Summaries of long posts, by channel id, then post `seq`
    summaries: HashMap<String, HashMap<u64, String>>,
}

/// Where an item of the HISTORY tab is in the channel's chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HistoryKind {
    /// A post of the channel: a message to members
    Post,
    /// A message typed to the coordinator, in its conversation
    Typed,
    /// A `/plan` request, in the chat of the member planning it
    Plan,
    /// A merge that landed in the channel's queue
    Merge,
}

/// One item of the HISTORY tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HistoryItem {
    /// The key its summary comes under: a post's place in its channel, a
    /// typed message's [`crate::events::prompt_key`]
    pub seq: u64,
    /// A post, a typed message or a `/plan` request
    pub kind: HistoryKind,
    /// For a `/plan` request, the member planning it (hex id)
    pub planner: Option<String>,
    /// What the user wrote
    pub text: String,
    /// Its summary, once the session sent one
    pub summary: Option<String>,
    /// When it was posted, or landed, in Unix milliseconds
    pub at_ms: u64,
    /// For a landed merge, its entry, target and agent
    pub landed: Option<LandedMerge>,
}

impl HistoryState {
    /// Start a channel at its newest message.
    pub(super) fn reset(&mut self) {
        self.selected = 0;
        self.scroll = 0;
        self.rows_area = None;
    }

    pub(super) fn forget_area(&mut self) {
        self.rows_area = None;
    }
}

impl App {
    /// The HISTORY tab's items: the user's posts in the open channel, the
    /// messages the user typed to its coordinator, the user's `/plan`
    /// requests and the merges that landed in its queue, newest first.
    #[must_use]
    pub(crate) fn channel_history(&self) -> Vec<HistoryItem> {
        let Some(channel) = self.open_channel() else {
            return Vec::new();
        };
        let summaries = self.channels.history.summaries.get(&channel.id);
        let posts: Vec<HistoryItem> = self
            .channels
            .posts_of(&channel.id)
            .iter()
            .chain(self.channels.plan_posts_of(&channel.id))
            .filter(|post| post.author == ChannelPostAuthor::User)
            .map(|post| item(post, summaries))
            .collect();
        let typed = self
            .chat_messages_of(&channel.coordinator_id)
            .map(|messages| typed_items(messages, summaries))
            .unwrap_or_default();
        let mut items = merge_newest_first(posts, typed);
        items.extend(self.landed_merges());
        // Stable, so items at the same moment keep their order.
        items.sort_by_key(|item| std::cmp::Reverse(item.at_ms));
        items
    }

    /// Highlighted item of the HISTORY tab.
    #[cfg(test)]
    #[must_use]
    pub(crate) const fn selected_history_item(&self) -> usize {
        self.channels.history.selected
    }

    /// HISTORY's rows for its `items`: each day's heading, then its items
    /// while it is open. A message with no time is on an unknown day.
    #[must_use]
    pub(crate) fn channel_history_rows(&self, items: &[HistoryItem]) -> Vec<DayRow> {
        day_rows(&history_days(items), |day| {
            self.channel_day_open(DayList::History, day)
        })
    }

    /// Keep the HISTORY tab's first row inside its `rows`, `lines` screen
    /// rows of them fitting, the highlighted of its `items` (or the folded
    /// day it is in) on screen; returns it.
    pub(crate) fn sync_channel_history_scroll(
        &mut self,
        rows: &[DayRow],
        items: &[HistoryItem],
        lines: usize,
    ) -> usize {
        let chosen = self
            .channels
            .history
            .selected
            .min(items.len().saturating_sub(1));
        let open = |day| self.channel_day_open(DayList::History, day);
        let selected = row_of_item(&history_days(items), open, chosen).unwrap_or(0);
        let state = &mut self.channels.history;
        state.selected = chosen;
        let from = state.scroll.min(selected);
        let visible = days::rows_that_fit(rows, HISTORY_ROWS, (from, lines));
        let at = (state.scroll, selected);
        state.scroll =
            self.panels
                .wheel
                .place(WheelList::ChannelHistory, at, (visible, rows.len()));
        state.scroll
    }

    /// HISTORY's rows as drawn last frame and the screen row of the list
    /// on its top row: the lines of the rows scrolled past.
    pub(in crate::app) fn channel_history_view(&self) -> (Option<Rect>, usize) {
        let state = &self.channels.history;
        let rows = self.channel_history_rows(&self.channel_history());
        (
            state.rows_area,
            days::line_of(&rows, HISTORY_ROWS, state.scroll),
        )
    }

    /// Record where the HISTORY tab's rows were drawn this frame.
    pub(crate) fn set_channel_history_rows(&mut self, area: Option<Rect>) {
        self.channels.history.rows_area = area;
    }

    /// Keep `summaries` of channel `channel_id`'s posts, by `seq`.
    pub(in crate::app) fn set_post_summaries(
        &mut self,
        channel_id: String,
        summaries: Vec<(u64, String)>,
    ) {
        self.channels
            .history
            .summaries
            .entry(channel_id)
            .or_default()
            .extend(summaries);
    }

    /// Row of the HISTORY tab drawn at a screen cell, on either of its
    /// screen rows: its index in the list, and what it is.
    pub(in crate::app) fn channel_history_hit(
        &self,
        column: u16,
        row: u16,
    ) -> Option<(usize, DayRow)> {
        let state = &self.channels.history;
        let area = state
            .rows_area
            .filter(|&rows| contains(Some(rows), column, row))?;
        let rows = self.channel_history_rows(&self.channel_history());
        let line = usize::from(row - area.y);
        let index = days::row_at_line(&rows, HISTORY_ROWS, (state.scroll, line))?;
        Some((index, *rows.get(index)?))
    }

    /// Row of the HISTORY tab drawn at a screen cell, a day heading or an
    /// item, by its index in the list.
    pub(in crate::app) fn channel_history_row_at(&self, column: u16, row: u16) -> Option<usize> {
        self.channel_history_hit(column, row)
            .map(|(index, _)| index)
    }

    /// Scroll the HISTORY tab `delta` items, as the wheel does, leaving
    /// the highlight where it is.
    pub(in crate::app) fn scroll_channel_history(&mut self, delta: isize) {
        let scroll = self.channels.history.scroll;
        self.channels.history.scroll = self.wheel_list(WheelList::ChannelHistory, scroll, delta);
    }

    /// Clicking an item highlights it and jumps the chat to its message;
    /// clicking a day's heading folds or opens the day.
    pub(in crate::app) fn click_channel_history(&mut self, column: u16, row: u16) {
        match self.channel_history_hit(column, row) {
            Some((_, DayRow::Day(day))) => self.toggle_channel_day(DayList::History, day),
            Some((_, DayRow::Item(index))) => {
                self.channels.history.selected = index;
                self.jump_to_history_item(index);
            }
            None => {}
        }
    }

    /// Jump the channel's chat to item `index`'s message, from a member's
    /// chat too, or open item `index`'s landed merge.
    fn jump_to_history_item(&mut self, index: usize) {
        let Some(item) = self.channel_history().get(index).cloned() else {
            return;
        };
        if matches!(item.kind, HistoryKind::Post | HistoryKind::Typed) {
            self.close_member_chat();
        }
        match item.kind {
            HistoryKind::Post => self.request_chat_jump(crate::renderer::post_block_key(item.seq)),
            HistoryKind::Typed => self.request_chat_jump_to_typed(item.seq, item.at_ms),
            HistoryKind::Plan => self.jump_to_plan_request(&item),
            HistoryKind::Merge => self.open_landed_merge(&item),
        }
    }
}

/// The day each of `items` was sent on; a message with no time is on an
/// unknown day.
fn history_days(items: &[HistoryItem]) -> Vec<Option<chrono::NaiveDate>> {
    (items.iter())
        .map(|item| day_of(Some(item.at_ms).filter(|&ms| ms > 0)))
        .collect()
}

/// `post` as an item, with its summary from `summaries` when it has one.
fn item(post: &ChannelPostView, summaries: Option<&HashMap<u64, String>>) -> HistoryItem {
    HistoryItem {
        seq: post.seq,
        kind: if post.planner.is_some() {
            HistoryKind::Plan
        } else {
            HistoryKind::Post
        },
        planner: post.planner.clone(),
        text: post.text.clone(),
        summary: summaries.and_then(|known| known.get(&post.seq)).cloned(),
        at_ms: post.at_ms,
        landed: None,
    }
}
