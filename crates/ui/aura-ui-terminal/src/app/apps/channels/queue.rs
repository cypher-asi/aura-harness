//! The open channel's QUEUE side tab: the merges of the channel's repo,
//! newest first, each a list item of [`QUEUE_ROWS`] rows, as MEMBERS
//! lists its members (see `renderer::channel_queue`).
//!
//! The keys move the highlight by entry: ↑↓ one, PgUp/PgDn a page,
//! Home/End to either end, and the list follows it. The wheel scrolls
//! the list and leaves the highlight where it is. Enter, or a click on
//! an entry off its links, opens the entry's full detail, a document
//! that scrolls by lines; Esc or a click on its `← QUEUE` row goes back
//! to the list. An entry that leaves the queue while shown gives the
//! list back.
//!
//! What can be done to an entry by hand ([`entry_actions`]) is a link on
//! its first row while it is lit, and a key on the highlighted entry (or
//! the one whose detail is open): `r` requeues a failed merge, `p`
//! prioritizes a waiting one (runs it next), `x` cancels a waiting one
//! and `u` unparks a parked one. A key the entry has no action for does
//! nothing. Each sends the one `QueueAction` its link does, with the
//! same action string; the tab keeps no state of its own about it, and
//! what came of it arrives as chat lines and a new `MergeQueueView`.

use crate::app::processes::SIDE_PAGE;
use crate::app::scroll::InfoScroll;
use crate::app::wheel_views::WheelList;
use crate::app::{contains, App, HoverTarget};
use crate::events::{parse_queue_action, MergeEntryView, MergeQueueView, MergeStateView, UiEvent};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use std::time::Instant;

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
    selected: usize,
    /// First entry on screen
    scroll: usize,
    /// Where the entries' rows were drawn this frame
    rows_area: Option<Rect>,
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

    /// Highlighted entry of QUEUE, counted from the newest.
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

    /// The entry QUEUE's keys act on: the one whose detail shows, else
    /// the highlighted one.
    fn channel_queue_target(&self) -> Option<&MergeEntryView> {
        self.channel_queue_detail().or_else(|| {
            let entries = &self.open_channel_queue()?.entries;
            entries.get(self.channels.queue.selected)
        })
    }

    /// Keep QUEUE's document (an entry's detail, or what an empty queue
    /// says) inside its `total` lines shown `visible` at a time,
    /// returning the first line to show.
    pub(crate) fn sync_channel_queue_scroll(&mut self, total: usize, visible: usize) -> usize {
        self.channels.queue.doc_scroll.sync(total, visible)
    }

    /// Keep QUEUE's first entry inside its `len` entries, `visible` of
    /// them fitting, following the highlight after a key; returns it.
    pub(crate) fn sync_channel_queue_rows(&mut self, len: usize, visible: usize) -> usize {
        let state = &mut self.channels.queue;
        state.selected = state.selected.min(len.saturating_sub(1));
        let at = (state.scroll, state.selected);
        state.scroll = self
            .panels
            .wheel
            .place(WheelList::ChannelQueue, at, (visible, len));
        state.scroll
    }

    /// Record where QUEUE's entries were drawn this frame, if they were.
    pub(crate) fn set_channel_queue_rows(&mut self, area: Option<Rect>) {
        self.channels.queue.rows_area = area;
    }

    /// QUEUE's entries as drawn last frame and the row of the list on
    /// their top row, while the list shows.
    pub(in crate::app) fn channel_queue_view(&self) -> Option<(Option<Rect>, usize)> {
        let state = &self.channels.queue;
        state
            .rows_area
            .map(|rows| (Some(rows), state.scroll * QUEUE_ROWS))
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

    /// Move QUEUE `delta` as the keys do: the highlight by entries, the
    /// list following it, or the open detail by lines.
    pub(in crate::app) fn move_channel_queue(&mut self, delta: isize) {
        if self.channel_queue_detail().is_some() {
            self.channels.queue.doc_scroll.by(delta);
            return;
        }
        self.panels.wheel.release(WheelList::ChannelQueue);
        let state = &mut self.channels.queue;
        state.selected = state.selected.saturating_add_signed(delta);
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

    /// Entry of QUEUE's list drawn at a screen cell, on any of its rows.
    pub(in crate::app) fn channel_queue_row_at(&self, column: u16, row: u16) -> Option<usize> {
        let state = &self.channels.queue;
        let rows = state
            .rows_area
            .filter(|&rows| contains(Some(rows), column, row))?;
        let index = state.scroll + usize::from(row - rows.y) / QUEUE_ROWS;
        let len = self
            .open_channel_queue()
            .map_or(0, |queue| queue.entries.len());
        (index < len).then_some(index)
    }

    /// What the pointer lights on QUEUE at a screen cell: a link, which
    /// underlines, a time, which shows in full, or an entry, which fills.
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
            .map(HoverTarget::ChannelQueueRow)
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
    /// anywhere else on an entry highlights it and opens its detail.
    pub(in crate::app) fn click_channel_queue(&mut self, column: u16, row: u16) {
        let Some(url) = self
            .channel_queue_link(column, row)
            .map(|(_, url)| url.to_string())
        else {
            if let Some(index) = self.channel_queue_row_at(column, row) {
                self.select_channel_queue(index);
                self.open_channel_queue_entry(index);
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
    /// queue, or to the queue itself.
    fn send_queue_action(&mut self, action: String, id: Option<String>) {
        let Some(channel_id) = self.channels.open.clone() else {
            return;
        };
        self.try_send_event(UiEvent::QueueAction {
            channel_id,
            action,
            id,
        });
    }

    /// The letter keys of QUEUE: `r`, `p`, `x` and `u` run the action of
    /// that key on the entry they act on, when it has one, and do nothing
    /// when it has not. Returns whether the key is one of them, so the
    /// input does not take it.
    pub(in crate::app) fn channel_queue_letter(&mut self, letter: char) -> bool {
        if !matches!(letter, 'r' | 'x' | 'u' | 'p') {
            return false;
        }
        let Some(entry) = self.channel_queue_target() else {
            return true;
        };
        let id = entry.id.clone();
        let action = entry_actions(entry)
            .iter()
            .find(|action| action.key == letter);
        if let Some(action) = action {
            let action = action.action.to_string();
            self.send_queue_action(action, Some(id));
        }
        true
    }

    /// Keys of QUEUE: on the list the arrows, page and end keys move the
    /// highlight and Enter opens its detail; on a detail they scroll it,
    /// and Esc goes back.
    pub(in crate::app) fn handle_channel_queue_key(&mut self, key: KeyEvent) {
        if self.channel_queue_detail().is_some() {
            if key.code == KeyCode::Esc {
                self.close_channel_queue_entry();
            } else {
                self.channels.queue.doc_scroll.key(key.code);
            }
            return;
        }
        match key.code {
            KeyCode::Up => self.move_channel_queue(-1),
            KeyCode::Down => self.move_channel_queue(1),
            KeyCode::PageUp => self.move_channel_queue(-SIDE_PAGE),
            KeyCode::PageDown => self.move_channel_queue(SIDE_PAGE),
            KeyCode::Home => self.select_channel_queue(0),
            KeyCode::End => self.select_channel_queue(usize::MAX),
            KeyCode::Enter => self.open_channel_queue_entry(self.channels.queue.selected),
            _ => {}
        }
    }
}
