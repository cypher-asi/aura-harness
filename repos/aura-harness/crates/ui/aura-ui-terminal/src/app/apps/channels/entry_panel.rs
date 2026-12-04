//! A merge of QUEUE in full, in a panel over the chat as a member's row
//! opens that member's chat: a click on an entry of QUEUE off its links
//! opens it (`renderer::detail::merge_entry`), and its close button or
//! Esc closes it while QUEUE keeps its list beside it. It shows every
//! fact the rows leave out, the run as it happens and the run's output;
//! its links (the branch, the PR, the agent, what can be done to it) and
//! its times work as they do on QUEUE.
//!
//! ## Invariants
//!
//! - While it is open the session sends its channel's runs' output, this
//!   merge's among them, as for the runner panel (`WatchMergeRunner`
//!   with the entry).
//! - An entry that left the queue while shown says so; the panel stays
//!   until closed.
//! - It opens at its top, so the facts show first. Scrolled to its
//!   bottom it follows the run's output as it comes; scrolling up stops
//!   that, and End starts it again (`runner_panel`).

use super::OutputRows;
use crate::app::{contains, App, DetailView, HoverTarget};
use crate::events::MergeEntryView;
use ratatui::layout::Rect;
use std::time::Instant;

/// A merge of a channel's queue over the chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryPanel {
    /// The channel whose queue holds it
    pub channel_id: String,
    /// Its entry's id
    pub entry_id: String,
    /// Whether it keeps its bottom on screen as output comes: once
    /// scrolled there, until scrolled up
    pub follow: bool,
    /// Its largest scroll in the last frame
    pub max_scroll: usize,
}

/// What the entry panel drew last frame for the pointer and the clock.
#[derive(Debug, Default)]
pub(in crate::app) struct EntryMarks {
    /// Each link by its place among them, where it is, and what it opens
    links: Vec<(usize, Rect, String)>,
    /// Each time by its place among them, and where it is
    times: Vec<(usize, Rect)>,
    /// When a time it shows next reads differently
    due: Option<Instant>,
}

impl App {
    /// Open entry `entry_id` of the open channel's queue over the chat.
    pub(crate) fn open_merge_entry(&mut self, entry_id: &str) {
        let Some(channel_id) = self.channels.open.clone() else {
            return;
        };
        self.channels.entry_marks = EntryMarks::default();
        self.open_detail(DetailView::MergeEntry(Box::new(EntryPanel {
            channel_id,
            entry_id: entry_id.to_string(),
            follow: false,
            max_scroll: 0,
        })));
    }

    /// The merge shown over the chat, if one is.
    #[must_use]
    pub(crate) fn merge_entry_panel(&self) -> Option<&EntryPanel> {
        match self.detail.view.as_ref() {
            Some(DetailView::MergeEntry(panel)) => Some(panel),
            _ => None,
        }
    }

    /// The output of the run the panel over the chat shows, every line
    /// it holds as the run printed it (no path shortened), one a line:
    /// what its `OUTPUT` heading's copy button copies.
    #[must_use]
    pub(crate) fn merge_entry_output_text(&self) -> Option<String> {
        let panel = self.merge_entry_panel()?;
        let run = self.runner_logs(&panel.channel_id)?.run(&panel.entry_id)?;
        let lines: Vec<_> = run.shown().collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// The entry the panel over the chat shows, while its queue holds it.
    #[must_use]
    pub(crate) fn merge_entry_shown(&self) -> Option<&MergeEntryView> {
        let panel = self.merge_entry_panel()?;
        self.channel_queue(&panel.channel_id)?
            .entries
            .iter()
            .find(|entry| entry.id == panel.entry_id)
    }

    /// Record what the entry panel drew this frame: each link with what
    /// it opens, each time, and when a time next reads differently.
    pub(crate) fn set_merge_entry_marks(
        &mut self,
        links: Vec<(usize, Rect, String)>,
        times: Vec<(usize, Rect)>,
        due: Option<Instant>,
    ) {
        self.channels.entry_marks = EntryMarks { links, times, due };
    }

    /// The entry panel's link at a screen cell, by its place, and what it
    /// opens.
    fn merge_entry_link(&self, column: u16, row: u16) -> Option<(usize, &str)> {
        self.merge_entry_panel()?;
        self.channels
            .entry_marks
            .links
            .iter()
            .find(|(_, area, _)| contains(Some(*area), column, row))
            .map(|(at, _, url)| (*at, url.as_str()))
    }

    /// What the pointer lights on the entry panel: a link, which
    /// underlines, or a time, which shows in full.
    pub(in crate::app) fn hovered_merge_entry(&self, column: u16, row: u16) -> Option<HoverTarget> {
        if let Some((at, _)) = self.merge_entry_link(column, row) {
            return Some(HoverTarget::MergeEntryLink(at));
        }
        self.merge_entry_panel()?;
        self.channels
            .entry_marks
            .times
            .iter()
            .find(|(_, area)| contains(Some(*area), column, row))
            .map(|(at, _)| HoverTarget::MergeEntryTime(*at))
    }

    /// A click on a view over the chat with links of its own: a merge's,
    /// or a thread's headers. Returns whether it was on one.
    pub(in crate::app) fn click_over_chat(&mut self, column: u16, row: u16) -> bool {
        self.click_merge_entry(column, row) || self.click_thread(column, row)
    }

    /// A click on the entry panel: a link opens or does what it says, as
    /// on QUEUE. Returns whether it was on one.
    fn click_merge_entry(&mut self, column: u16, row: u16) -> bool {
        let Some(url) = self
            .merge_entry_link(column, row)
            .map(|(_, url)| url.to_string())
        else {
            return false;
        };
        self.follow_queue_link(&url);
        true
    }

    /// Whether a time the entry panel shows reads differently by now, so
    /// the screen is drawn again.
    pub(in crate::app) fn take_merge_entry_due(&mut self) -> bool {
        let marks = &mut self.channels.entry_marks;
        let due = marks.due.is_some_and(|due| Instant::now() >= due);
        if due {
            marks.due = None;
        }
        due && self.merge_entry_panel().is_some()
    }

    /// The wrapped rows of the shown merge's run, taken out to lay it out
    /// beside the run it measures; [`Self::put_output_rows`] gives them
    /// back.
    pub(crate) fn take_output_rows(&mut self) -> OutputRows {
        std::mem::take(&mut self.channels.output_rows)
    }

    /// Keep `rows` for the next frame.
    pub(crate) fn put_output_rows(&mut self, rows: OutputRows) {
        self.channels.output_rows = rows;
    }
}
