//! The open channel's QUEUE side tab: the merges of the channel's repo,
//! newest first, each a list item of [`QUEUE_ROWS`] rows, as MEMBERS
//! lists its members (see `renderer::channel_queue`).
//!
//! The merges are listed by when each last changed, newest first, as the
//! coordinator's `queue_status` lists them, under the day of that change,
//! a heading that folds the day (see `queue_rows`). The wheel scrolls the list. A click on an entry off its links opens
//! the entry's full detail, a document that scrolls by lines; a click on
//! its `← QUEUE` row goes back to the list. An entry that leaves the
//! queue while shown gives the list back.
//!
//! What can be done to an entry by hand ([`entry_actions`]) is a link on
//! its first row while the pointer is on it, and in its detail: requeue
//! a failed merge, prioritize a waiting one (run it next), cancel a
//! waiting one and unpark a parked one. Each sends one `QueueAction`
//! with its action string; the tab keeps no state of its own about it,
//! and what came of it arrives as chat lines and a new `MergeQueueView`.
//!
//! Above the list, `Clear the history` clears the finished merges from
//! view once the next key is `y` ([`CLEAR_HISTORY`]); waiting and testing
//! ones stay, and the queue keeps every merge on disk.

use super::folds::DayList;
use crate::app::days::DayRow;
use crate::app::scroll::InfoScroll;
use crate::app::wheel_views::WheelList;
use crate::app::{contains, App, HoverTarget, NotificationType};
use crate::events::{parse_queue_action, MergeEntryView, MergeQueueView, MergeStateView, UiEvent};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use std::time::Instant;

/// The `QueueAction` that clears the finished history, asked to confirm.
pub(crate) const CLEAR_HISTORY: &str = "clear_history";

/// Rows each entry takes: its title, its branch, its state and timing,
/// then why it stopped or its PR.
pub(crate) const QUEUE_ROWS: usize = 4;

/// The link QUEUE's `← QUEUE` row opens: back from an entry's detail to
/// the list. No page and no `aura-queue:` action.
pub(crate) const QUEUE_BACK_LINK: &str = "aura-queue-back";

/// Which link of QUEUE a link is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum QueueLink {
    /// A link of a document: the lines above the list (the hold), or the
    /// open entry's detail, by its place among them
    Line(usize),
    /// Link `nth` of list entry `entry`: its code, branch and PR first,
    /// then its actions, so the actions showing while it is lit leave
    /// the others where they were
    Entry(usize, usize),
}

/// Something that can be done to an entry by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EntryAction {
    /// The `QueueAction` it sends
    pub action: &'static str,
    /// How the detail names it
    pub label: &'static str,
    /// How the entry's first row names it
    pub short: &'static str,
    /// Its key on the highlighted entry
    pub key: char,
}

const REQUEUE: EntryAction = EntryAction {
    action: "requeue",
    label: "Queue again",
    short: "requeue",
    key: 'r',
};
const UNPARK: EntryAction = EntryAction {
    action: "unpark",
    label: "Let it run",
    short: "let run",
    key: 'u',
};
const PRIORITIZE: EntryAction = EntryAction {
    action: "prioritize",
    label: "Run next",
    short: "run next",
    key: 'p',
};
const CANCEL: EntryAction = EntryAction {
    action: "cancel",
    label: "Cancel",
    short: "cancel",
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
    /// The entry whose full detail shows, by id
    detail: Option<String>,
    /// How far the detail, or the note of an empty queue, is scrolled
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
    /// Where the pointer last moved to, for an entry whose buttons show
    /// once the pointer lights it (see `settle_queue_hover`)
    pointer: Option<(u16, u16)>,
}

impl QueueState {
    /// Start a channel at its newest merge, with the list showing.
    pub(super) fn reset(&mut self) {
        self.selected = 0;
        self.scroll = 0;
        self.rows_area = None;
        self.detail = None;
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
    /// tab, in place of the one before.
    pub(in crate::app) fn set_merge_queue(&mut self, channel_id: String, queue: MergeQueueView) {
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
            live.apply(update);
        }
    }

    /// Highlighted entry of QUEUE, counted from the newest.
    #[cfg(test)]
    #[must_use]
    pub(crate) const fn selected_channel_queue_entry(&self) -> usize {
        self.channels.queue.selected
    }

    /// The entry whose full detail QUEUE shows, while it is still in the
    /// queue.
    #[must_use]
    pub(crate) fn channel_queue_detail(&self) -> Option<&MergeEntryView> {
        let id = self.channels.queue.detail.as_deref()?;
        self.open_channel_queue()?
            .entries
            .iter()
            .find(|entry| entry.id == id)
    }

    /// Keep QUEUE's document (an entry's detail, or what an empty queue
    /// says) inside its `total` lines shown `visible` at a time,
    /// returning the first line to show.
    pub(crate) fn sync_channel_queue_scroll(&mut self, total: usize, visible: usize) -> usize {
        self.channels.queue.doc_scroll.sync(total, visible)
    }

    /// Record where QUEUE's entries were drawn this frame, if they were.
    pub(crate) fn set_channel_queue_rows(&mut self, area: Option<Rect>) {
        self.channels.queue.rows_area = area;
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

    /// Scroll QUEUE `delta` as the wheel does: the list an entry a notch,
    /// leaving the highlight where it is, or the open detail by lines.
    pub(in crate::app) fn wheel_channel_queue(&mut self, delta: isize) {
        if self.channel_queue_detail().is_some() {
            self.channels.queue.doc_scroll.by(delta);
            return;
        }
        let scroll = self.channels.queue.scroll;
        let scroll = self.wheel_list(WheelList::ChannelQueue, scroll, delta.signum());
        self.channels.queue.scroll = scroll;
    }

    /// Highlight entry `index`, the last one for an index past them.
    fn select_channel_queue(&mut self, index: usize) {
        self.panels.wheel.release(WheelList::ChannelQueue);
        let len = self
            .open_channel_queue()
            .map_or(0, |queue| queue.entries.len());
        self.channels.queue.selected = index.min(len.saturating_sub(1));
    }

    /// Show entry `index`'s full detail in place of the list.
    fn open_channel_queue_entry(&mut self, index: usize) {
        let Some(id) = self
            .open_channel_queue()
            .and_then(|queue| queue.entries.get(index))
            .map(|entry| entry.id.clone())
        else {
            return;
        };
        self.channels.queue.detail = Some(id);
        self.channels.queue.doc_scroll = InfoScroll::default();
        self.channels.queue.rows_area = None;
    }

    /// Back from an entry's detail to the list, the highlight on it.
    fn close_channel_queue_entry(&mut self) -> bool {
        let Some(id) = self.channels.queue.detail.take() else {
            return false;
        };
        let at = self
            .open_channel_queue()
            .and_then(|queue| queue.entries.iter().position(|entry| entry.id == id));
        if let Some(at) = at {
            self.select_channel_queue(at);
        }
        true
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
        self.settle_queue_hover();
    }

    /// Note where the pointer moved to.
    pub(in crate::app) const fn note_queue_pointer(&mut self, column: u16, row: u16) {
        self.channels.queue.pointer = Some((column, row));
    }

    /// An entry the pointer lit shows its buttons, and one may now be
    /// under the pointer that has not moved: the hover goes to that
    /// button, as the next move would take it. Only the entry's own
    /// buttons take it, so the wheel still leaves the hover alone.
    fn settle_queue_hover(&mut self) {
        let Some(HoverTarget::ChannelQueueRow(entry)) = self.hover else {
            return;
        };
        let Some((column, row)) = self.channels.queue.pointer else {
            return;
        };
        let target = self.hover_target(column, row);
        if let Some(HoverTarget::ChannelQueueLink(QueueLink::Entry(at, _))) = target {
            if at == entry {
                self.hover = target;
            }
        }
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
    /// opens that agent, an action runs, `← QUEUE` goes back to the list;
    /// anywhere else on an entry highlights it and opens its detail, and
    /// on a day heading folds or opens that day.
    pub(in crate::app) fn click_channel_queue(&mut self, column: u16, row: u16) {
        let Some(url) = self
            .channel_queue_link(column, row)
            .map(|(_, url)| url.to_string())
        else {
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
        if url == QUEUE_BACK_LINK {
            self.close_channel_queue_entry();
        } else if let Some(agent_id) = crate::app::agent_links::agent_link_id(&url) {
            // An entry's agent opens it, as an agent code in the chat does.
            self.open_agent_link(agent_id);
        } else if let Some((action, id)) = parse_queue_action(&url) {
            self.send_queue_action(action, id);
        } else {
            self.open_link(&url);
        }
    }

    /// Ask the session to do `action` to entry `id` of the open channel's
    /// queue, or to the queue itself. Clearing the history asks to
    /// confirm first ([`CLEAR_HISTORY`]).
    fn send_queue_action(&mut self, action: String, id: Option<String>) {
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
