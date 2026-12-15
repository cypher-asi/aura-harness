//! What of the queue the panel shows: its first view of at most
//! [`MAX_VISIBLE_ROWS`] entries, expanded by `+N more` and taken back by
//! `Show less`, and the window the wheel and `+N more` move through.

use super::{QueueSpot, MAX_VISIBLE_ROWS};
use crate::app::App;
use ratatui::layout::Rect;

impl App {
    /// Whether `+N more` expanded the panel past its first view. Only a
    /// queue longer than that view can be expanded.
    #[must_use]
    pub(crate) fn queue_expanded(&self) -> bool {
        self.queue_panel.expanded.is_some() && self.queue().len() > MAX_VISIBLE_ROWS
    }

    /// Show the entries after those on screen (`+N more`), or by `delta`
    /// entries for the wheel, the first view's place kept for the next
    /// frame.
    pub(crate) fn scroll_queue(&mut self, delta: isize) {
        let shown = self.queue_panel.areas.rows.len().max(1);
        let last_start = self.queue().len().saturating_sub(shown);
        let from = self.queue_first_visible(shown);
        self.queue_panel.scroll = from.saturating_add_signed(delta).min(last_start);
    }

    /// The entries' rows, while some are off screen: the wheel over them
    /// scrolls the panel, not the chat.
    #[must_use]
    pub(crate) fn queue_scroll_rows(&self) -> Option<Rect> {
        let areas = &self.queue_panel.areas;
        areas.more?;
        let first = areas.rows.first()?.row;
        let last = areas.rows.last()?.row;
        Some(Rect {
            height: last.bottom() - first.y,
            ..first
        })
    }

    /// The header's `+N more`: in the first view it expands the panel
    /// from the entry it showed first; expanded, or with a queue the
    /// first view would fit but for a short screen, it shows the next
    /// page of entries.
    pub(super) fn queue_more(&mut self) {
        let shown = self.queue_panel.areas.rows.len().max(1);
        let from = self.queue_first_visible(shown);
        if !self.queue_expanded() && self.queue().len() > MAX_VISIBLE_ROWS {
            self.queue_panel.expanded = Some(from);
            self.queue_panel.scroll = from;
            return;
        }
        let page = isize::try_from(shown).unwrap_or(isize::MAX);
        let last_start = self.queue().len().saturating_sub(shown);
        // Past the end, back to the first page.
        self.queue_panel.scroll = if from >= last_start {
            0
        } else {
            from.saturating_add_signed(page).min(last_start)
        };
    }

    /// Back to the view the panel had before `+N more` expanded it
    /// (`Show less`), with `+N more` again. Returns whether it was
    /// expanded.
    pub(crate) fn show_less_queue(&mut self) -> bool {
        let expanded = self.queue_expanded();
        self.collapse_queue_view();
        if self.queue_panel.hover == Some(QueueSpot::Less) {
            self.queue_panel.hover = None;
        }
        expanded
    }

    /// Forget an expanded view, the first view's place put back: on
    /// `Show less`, a fold, another agent's queue, or a queue that fits
    /// the first view again.
    pub(super) fn collapse_queue_view(&mut self) {
        if let Some(first) = self.queue_panel.expanded.take() {
            self.queue_panel.scroll = first;
        }
    }
}
