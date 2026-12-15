//! The open channel's QUEUE side tab: the merges of the channel's repo,
//! newest first, each a list item of [`QUEUE_ROWS`] rows, as MEMBERS
//! lists its members (see `renderer::channel_queue`).
//!
//! The merges are listed newest queued first ([`newest_queued_first`]),
//! under the day each was queued on, a heading that folds the day (see
//! `queue_rows`). Nothing moves as an entry starts, splits out of a
//! batch, retries or lands; only a new entry comes in, on top. The wheel scrolls the
//! list. A click on an entry off its links highlights it and opens it in
//! full in a panel over the chat (see `entry_panel`), the list staying
//! beside it.
//!
//! What can be done to an entry by hand ([`entry_actions`]) is in its
//! right-click menu (see `queue_menu`) and in its detail, never on its
//! row, so the pointer only lights the entry: requeue a failed merge,
//! prioritize a waiting one (run it next), cancel a waiting one and
//! unpark a parked one. Each sends one `QueueAction` with its action
//! string; the tab keeps no state of its own about it, and what came of
//! it arrives as chat lines and a new `MergeQueueView`.
//!
//! On the target's row above the list, the clear button clears the
//! finished merges from view once the next key is `y` ([`CLEAR_HISTORY`]);
//! waiting and testing ones stay, and the queue keeps every merge on disk.

use super::folds::DayList;
use crate::app::days::DayRow;
use crate::app::scroll::InfoScroll;
use crate::app::wheel_views::WheelList;
use crate::app::{contains, App, HoverTarget, NotificationType};
use crate::events::{
    parse_entry_details, parse_queue_action, MergeEntryView, MergeQueueView, MergeStateView,
    UiEvent,
};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use std::time::Instant;

/// The `QueueAction` that clears the finished history, asked to confirm.
pub(crate) const CLEAR_HISTORY: &str = "clear_history";

/// Rows each entry takes: its title, its branch, its state and timing,
/// then why it stopped or its PR.
pub(crate) const QUEUE_ROWS: usize = 4;

/// Which link of QUEUE a link is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum QueueLink {
    /// A link of a document: the lines above the list (the hold), or an
    /// entry in full, by its place among them
    Line(usize),
    /// Link `nth` of list entry `entry`: its agent's code (0), its branch
    /// (1), which opens its details, its PR (2), the arrow (3) that
    /// opens its PR or branch on GitHub, and its title
    /// ([`ENTRY_TITLE`]), which shows its hover card
    Entry(usize, usize),
}

/// Which link of a QUEUE entry its title is ([`QueueLink::Entry`]):
/// under the pointer it underlines and the entry's hover card shows
/// (`renderer::merge_card`); a click opens the entry as its row does.
pub(crate) const ENTRY_TITLE: usize = 4;

/// Something that can be done to an entry by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EntryAction {
    /// The `QueueAction` it sends
    pub action: &'static str,
    /// How the detail and the entry's menu name it
    pub label: &'static str,
    /// Its key on the highlighted entry
    pub key: char,
}

const REQUEUE: EntryAction = EntryAction {
    action: "requeue",
    label: "Queue again",
    key: 'r',
};
const UNPARK: EntryAction = EntryAction {
    action: "unpark",
    label: "Let it run",
    key: 'u',
};
const PRIORITIZE: EntryAction = EntryAction {
    action: "prioritize",
    label: "Run next",
    key: 'p',
};
const CANCEL: EntryAction = EntryAction {
    action: "cancel",
    label: "Cancel",
    key: 'x',
};

/// What can be done to `entry` by hand: a failed merge queued again, a
/// waiting one run next or cancelled, a parked one let run too. Nothing
/// for one without an id.
#[must_use]
pub(crate) fn entry_actions(entry: &MergeEntryView) -> &'static [EntryAction] {
    if entry.id.trim().is_empty() {
        return &[];
    }
    match entry.state {
        MergeStateView::Failed => &[REQUEUE],
        MergeStateView::Queued if entry.parked => &[UNPARK, PRIORITIZE, CANCEL],
        MergeStateView::Queued => &[PRIORITIZE, CANCEL],
        MergeStateView::Running | MergeStateView::Merged | MergeStateView::Superseded => &[],
    }
}

/// QUEUE's order: newest queued first, the higher id first on a tie
/// (`q1024` before `q1023`), so the newest entry is always on top and
/// nothing moves as entries start, split out of a batch, retry or land.
/// The hub sends them so; a hub of an older build sent them by last
/// change, so the tab sorts each queue it is sent too. A time that does
/// not parse goes last.
pub(crate) fn newest_queued_first(a: &MergeEntryView, b: &MergeEntryView) -> std::cmp::Ordering {
    let queued = |entry: &MergeEntryView| {
        chrono::DateTime::parse_from_rfc3339(entry.queued_at.trim())
            .ok()
            .map(|at| at.timestamp_micros())
    };
    let seq = |entry: &MergeEntryView| {
        let id = entry.id.trim();
        id.strip_prefix('q').and_then(|n| n.parse::<u64>().ok())
    };
    queued(b)
        .cmp(&queued(a))
        .then_with(|| seq(b).cmp(&seq(a)))
        .then_with(|| b.id.cmp(&a.id))
}

/// Where the QUEUE tab is, and what it drew for the pointer and clock.
#[derive(Debug, Default)]
pub(crate) struct QueueState {
    /// Highlighted entry, counted from the newest
    pub(super) selected: usize,
    /// First row of the list on screen, a day heading or an entry (see
    /// `queue_rows`)
    pub(super) scroll: usize,
    /// Where the list's rows were drawn this frame
    pub(super) rows_area: Option<Rect>,
    /// The line of the list's content on the top of its rows this frame:
    /// the first row's top, or above the end so the end meets the bottom
    pub(super) top_line: usize,
    /// How far the note of an empty queue is scrolled
    doc_scroll: InfoScroll,
    /// Where QUEUE drew each link this frame, with what it opens
    links: Vec<(QueueLink, Rect, String)>,
    /// Where QUEUE drew each time of a document this frame, by its place
    /// among them
    times: Vec<(usize, Rect)>,
    /// When a time QUEUE shows next reads differently, so the tab is
    /// drawn again then
    time_due: Option<Instant>,
    /// The channel whose QUEUE tab last asked for older merges, and how
    /// many merges it showed then: it asks once per page shown
    older_asked: Option<(String, usize)>,
}

impl QueueState {
    /// Start a channel at its newest merge, with the list showing.
    pub(super) fn reset(&mut self) {
        self.selected = 0;
        self.scroll = 0;
        self.rows_area = None;
        self.top_line = 0;
        self.doc_scroll = InfoScroll::default();
    }

    pub(super) fn forget_area(&mut self) {
        self.rows_area = None;
    }
}

impl App {
    /// The merge queue of the open channel's repo, once the session sent
    /// it. `None` with no channel open.
    #[must_use]
    pub(crate) fn open_channel_queue(&self) -> Option<&MergeQueueView> {
        let id = self.channels.open.as_deref()?;
        self.channels.merge_queues.get(id)
    }

    /// The merge queue of channel `id`'s repo, once the session sent it.
    #[must_use]
    pub(crate) fn channel_queue(&self, id: &str) -> Option<&MergeQueueView> {
        self.channels.merge_queues.get(id)
    }

    /// Keep the merge queue of channel `channel_id`'s repo, for its QUEUE
    /// tab, in place of the one before, newest queued first
    /// ([`newest_queued_first`]) whatever order the session sent it in.
    pub(in crate::app) fn set_merge_queue(
        &mut self,
        channel_id: String,
        mut queue: MergeQueueView,
    ) {
        queue.entries.sort_by(newest_queued_first);
        self.channels.merge_queues.insert(channel_id, queue);
    }

    /// Take in what entry `entry_id` of channel `channel_id`'s queue just
    /// did; nothing for an entry the queue last sent doesn't follow live
    /// (it ended since, and the next queue says so).
    pub(in crate::app) fn merge_live(
        &mut self,
        channel_id: &str,
        entry_id: &str,
        update: aura_ui::events::LiveUpdate,
    ) {
        let live = self
            .channels
            .merge_queues
            .get_mut(channel_id)
            .and_then(|queue| queue.live.iter_mut().find(|live| live.id == entry_id));
        if let Some(live) = live {
            live.apply_at(update, chrono::Utc::now().timestamp());
        }
    }

    /// Highlighted entry of QUEUE, counted from the newest.
    #[cfg(test)]
    #[must_use]
    pub(crate) const fn selected_channel_queue_entry(&self) -> usize {
        self.channels.queue.selected
    }

    /// Keep QUEUE's document (what an empty queue says) inside its `total` lines shown `visible` at a time,
    /// returning the first line to show.
    pub(crate) fn sync_channel_queue_scroll(&mut self, total: usize, visible: usize) -> usize {
        self.channels.queue.doc_scroll.sync(total, visible)
    }

    /// Record where QUEUE's entries were drawn this frame, if they were.
    pub(crate) fn set_channel_queue_rows(&mut self, area: Option<Rect>) {
        self.channels.queue.rows_area = area;
    }

    /// Record the line of QUEUE's list on the top of its rows this frame.
    pub(crate) fn set_channel_queue_top_line(&mut self, line: usize) {
        self.channels.queue.top_line = line;
    }

    /// QUEUE's entries as drawn last frame and the row of the list on
    /// their top row, while the list shows.
    pub(in crate::app) fn channel_queue_view(&self) -> Option<(Option<Rect>, usize)> {
        let rows = self.channels.queue.rows_area?;
        Some((Some(rows), self.channel_queue_top_line()))
    }

    /// The last entry of QUEUE is on screen: when its queue has older
    /// merges than it shows, ask the session for the next page, once for
    /// each page shown.
    pub(crate) fn queue_end_reached(&mut self) {
        let Some(id) = self.channels.open.clone() else {
            return;
        };
        let Some(queue) = self.channels.merge_queues.get(&id) else {
            return;
        };
        if queue.older == 0 {
            return;
        }
        let asked = (id, queue.entries.len());
        if self.channels.queue.older_asked.as_ref() == Some(&asked) {
            return;
        }
        let channel_id = asked.0.clone();
        if self.try_send_event(UiEvent::LoadOlderMerges { channel_id }) {
            self.channels.queue.older_asked = Some(asked);
        }
    }

    /// Scroll QUEUE `delta` entries or day headings, as the wheel does,
    /// leaving the highlight where it is.
    pub(in crate::app) fn wheel_channel_queue(&mut self, delta: isize) {
        let scroll = self.channels.queue.scroll;
        let scroll = self.wheel_list(WheelList::ChannelQueue, scroll, delta);
        self.channels.queue.scroll = scroll;
    }

    /// Highlight entry `index`, the last one for an index past them.
    pub(super) fn select_channel_queue(&mut self, index: usize) {
        self.panels.wheel.release(WheelList::ChannelQueue);
        let len = self
            .open_channel_queue()
            .map_or(0, |queue| queue.entries.len());
        self.channels.queue.selected = index.min(len.saturating_sub(1));
    }

    /// Show entry `index` in full over the chat.
    fn open_channel_queue_entry(&mut self, index: usize) {
        let id = self
            .open_channel_queue()
            .and_then(|queue| queue.entries.get(index))
            .map(|entry| entry.id.clone());
        if let Some(id) = id {
            self.open_merge_entry(&id);
        }
    }

    /// Record what QUEUE drew this frame for the pointer and the clock:
    /// each link with what it opens, each time of a document by its place
    /// among them, and when a time next reads differently.
    pub(crate) fn set_channel_queue_marks(
        &mut self,
        links: Vec<(QueueLink, Rect, String)>,
        times: Vec<(usize, Rect)>,
        due: Option<Instant>,
    ) {
        let state = &mut self.channels.queue;
        state.links = links;
        state.times = times;
        state.time_due = due;
    }

    /// The link QUEUE drew at a screen cell, if any, and what it opens.
    fn channel_queue_link(&self, column: u16, row: u16) -> Option<(QueueLink, &str)> {
        self.channels
            .queue
            .links
            .iter()
            .find(|(_, area, _)| contains(Some(*area), column, row))
            .map(|(key, _, url)| (*key, url.as_str()))
    }

    /// Where QUEUE drew link `key` this frame, if it did.
    pub(in crate::app) fn channel_queue_link_area(&self, key: QueueLink) -> Option<Rect> {
        (self.channels.queue.links.iter())
            .find(|(drawn, _, _)| *drawn == key)
            .map(|(_, area, _)| *area)
    }

    /// What the pointer lights on QUEUE at a screen cell: a link, which
    /// underlines, a time, which shows in full, or an entry or a day
    /// heading, which fills.
    pub(in crate::app) fn hovered_channel_queue(
        &self,
        column: u16,
        row: u16,
    ) -> Option<HoverTarget> {
        if let Some((key, _)) = self.channel_queue_link(column, row) {
            return Some(HoverTarget::ChannelQueueLink(key));
        }
        let time = self
            .channels
            .queue
            .times
            .iter()
            .find(|(_, area)| contains(Some(*area), column, row));
        if let Some((at, _)) = time {
            return Some(HoverTarget::ChannelQueueTime(*at));
        }
        self.channel_queue_row_at(column, row)
            .map(|(at, row)| match row {
                DayRow::Day(_) => HoverTarget::ChannelQueueDay(at),
                DayRow::Item(index) => HoverTarget::ChannelQueueRow(index),
            })
    }

    /// When the soonest time QUEUE showed last frame reads differently.
    #[cfg(test)]
    pub(crate) const fn channel_queue_time_due(&self) -> Option<Instant> {
        self.channels.queue.time_due
    }

    /// Whether a time QUEUE shows reads differently by now, so the screen
    /// is drawn again; the next draw records when the next one does.
    pub(in crate::app) fn take_channel_queue_time_due(&mut self) -> bool {
        let state = &mut self.channels.queue;
        let due = state.time_due.is_some_and(|due| Instant::now() >= due);
        if due {
            state.time_due = None;
        }
        due
    }

    /// A click on QUEUE: a branch or PR opens its page, an entry's agent
    /// opens that agent, a button of the target's row runs; anywhere else on an entry
    /// highlights it and opens it over the chat, and on a day heading
    /// folds or opens that day.
    pub(in crate::app) fn click_channel_queue(&mut self, column: u16, row: u16) {
        let link = self
            .channel_queue_link(column, row)
            .map(|(key, url)| (key, url.to_string()));
        let Some(url) = link.and_then(|(key, url)| match key {
            QueueLink::Entry(_, ENTRY_TITLE) => None,
            _ => Some(url),
        }) else {
            match self.channel_queue_row_at(column, row) {
                Some((_, DayRow::Day(day))) => self.toggle_channel_day(DayList::Queue, day),
                Some((_, DayRow::Item(index))) => {
                    self.select_channel_queue(index);
                    self.open_channel_queue_entry(index);
                }
                None => {}
            }
            return;
        };
        self.follow_queue_link(&url);
    }

    /// Follow a link of QUEUE or of a merge over the chat: an entry's
    /// agent opens that agent, as an agent code in the chat does, its
    /// branch opens its details in a modal, an action runs, and the arrow
    /// or a PR opens its page.
    pub(in crate::app) fn follow_queue_link(&mut self, url: &str) {
        if let Some(agent_id) = crate::app::agent_links::agent_link_id(url) {
            self.open_agent_link(agent_id);
        } else if let Some(entry_id) = parse_entry_details(url) {
            self.open_entry_modal(entry_id);
        } else if let Some((action, id)) = parse_queue_action(url) {
            self.send_queue_action(action, id);
        } else if url.starts_with("aura-github:") {
            if self.chat.hold_links {
                self.chat.opened_links.push(url.to_string());
            }
            if self.try_send_event(UiEvent::ResolveQueuePage(url.to_string())) {
                self.pending.queue_page = Some(url.to_string());
            } else if !self.chat.hold_links {
                self.queue_page_unavailable();
            }
        } else {
            self.queue_page_unavailable();
        }
    }

    pub(in crate::app) fn queue_page_unavailable(&mut self) {
        self.notifications.show(Some((
            "Queue link unavailable: GitHub could not verify the recorded PR or commit."
                .to_string(),
            NotificationType::Warning,
        )));
    }

    /// Ask the session to do `action` to entry `id` of the open channel's
    /// queue, or to the queue itself. Clearing the history asks to
    /// confirm first ([`CLEAR_HISTORY`]).
    pub(super) fn send_queue_action(&mut self, action: String, id: Option<String>) {
        let Some(channel_id) = self.channels.open.clone() else {
            return;
        };
        if action == CLEAR_HISTORY {
            self.notifications.show(Some((
                "Clear the merge queue's finished history? Waiting and testing merges stay. \
                 Press y to confirm"
                    .to_string(),
                NotificationType::Warning,
            )));
            self.pending.clear_queue_history = Some(channel_id);
            return;
        }
        self.try_send_event(UiEvent::QueueAction {
            channel_id,
            action,
            id,
        });
    }

    /// Resolve a pending clear of a queue's history with `key`: `y` clears
    /// it, anything else cancels. Returns `false` when nothing was pending.
    pub(in crate::app) fn handle_pending_clear_queue_history(&mut self, key: KeyEvent) -> bool {
        let Some(channel_id) = self.pending.clear_queue_history.take() else {
            return false;
        };
        if matches!(key.code, KeyCode::Char('y' | 'Y')) {
            self.try_send_event(UiEvent::QueueAction {
                channel_id,
                action: CLEAR_HISTORY.to_string(),
                id: None,
            });
        } else {
            self.notifications
                .show(Some(("Cancelled".to_string(), NotificationType::Warning)));
        }
        true
    }
}
