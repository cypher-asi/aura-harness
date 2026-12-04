//! Scrolling the chat and the panels: the wheel, the page keys, and
//! keeping each list's scroll on its highlight and each info tab's inside
//! its document.

use super::App;
use crate::app::wheel_views::WheelList;
use crossterm::event::{KeyModifiers, MouseEventKind};
use std::mem;

/// Where a chat off screen was left scrolled, to scroll it back there when
/// it comes back: the lines below its view, and how long it was then, so
/// lines that came meanwhile push it up as they would have on screen (see
/// [`App::sync_chat_scroll`]).
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct ChatPlace {
    /// Lines below the view (0 follows the end)
    offset: usize,
    /// Lines the chat had when last drawn
    lines: usize,
}

/// How far an info tab (POLICIES, HOST, a channel's INFO), a read-only
/// document, is scrolled. The wheel moves it; the renderer keeps it inside
/// the document with [`Self::sync`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct InfoScroll {
    /// First line on screen
    first: usize,
}

impl InfoScroll {
    /// Move `delta` lines, as the wheel does.
    pub(crate) fn by(&mut self, delta: isize) {
        self.first = self.first.saturating_add_signed(delta);
    }

    /// Keep the scroll inside a document `total` lines long shown
    /// `visible` at a time, returning the first line to show.
    pub(crate) fn sync(&mut self, total: usize, visible: usize) -> usize {
        self.first = self.first.min(total.saturating_sub(visible));
        self.first
    }
}

impl App {
    /// Clamp the scroll offset to a maximum value.
    pub fn clamp_scroll(&mut self, max: usize) {
        self.scroll_offset = self.scroll_offset.min(max);
    }

    /// Fit the chat scroll position to a conversation `total_lines` long shown
    /// `visible_rows` at a time, returning the first line to draw.
    ///
    /// While scrolled up, lines added at the bottom push the offset up by as
    /// much, so the lines on screen stay put instead of sliding away under
    /// streaming output. `reflowed` means every line moved (the width
    /// changed), so there is nothing to keep in place.
    pub fn sync_chat_scroll(
        &mut self,
        total_lines: usize,
        visible_rows: usize,
        reflowed: bool,
    ) -> usize {
        if self.scroll_offset > 0 && !reflowed {
            self.scroll_offset = self
                .scroll_offset
                .saturating_add(total_lines)
                .saturating_sub(self.chat.line_count);
        }
        self.chat.line_count = total_lines;
        let bottom_start = total_lines.saturating_sub(visible_rows);
        self.scroll_offset = self.scroll_offset.min(bottom_start);
        bottom_start - self.scroll_offset
    }

    /// Scroll the chat on screen to `place`, as another chat comes on
    /// screen, and return where it was. A message held at the top is let
    /// go, and the blank rows kept for it are left out of the place, so
    /// the chat comes back as it would have without them.
    pub(super) fn replace_chat_place(&mut self, place: ChatPlace) -> ChatPlace {
        let pad = self.take_sent_pad();
        let left = ChatPlace {
            offset: mem::replace(&mut self.scroll_offset, place.offset),
            lines: mem::replace(&mut self.chat.line_count, place.lines),
        };
        ChatPlace {
            offset: left.offset.saturating_sub(pad),
            lines: left.lines.saturating_sub(pad),
        }
    }

    /// Lines PageUp/PageDown move the chat: a screenful, less two lines
    /// kept for context.
    pub(crate) fn chat_page_rows(&self) -> usize {
        self.areas
            .chat_text
            .map_or(5, |area| usize::from(area.height).saturating_sub(2).max(1))
    }

    /// Scroll the chat to the first message.
    pub(crate) fn scroll_chat_to_top(&mut self) {
        self.scroll_offset = usize::MAX;
    }

    /// Scroll the chat to the end and keep following new output, letting
    /// go of a message held at the top.
    pub(crate) fn scroll_chat_to_bottom(&mut self) {
        self.forget_sent_top();
        self.scroll_offset = 0;
    }

    /// Scroll the view in the chat panel up `lines`, as PageUp and the
    /// wheel over it do: the flow, a benchmark, the LOG tab, or the chat.
    pub fn scroll_up(&mut self, lines: usize) {
        let delta = -isize::try_from(lines).unwrap_or(isize::MAX);
        if self.flow.is_open() {
            self.scroll_flow(MouseEventKind::ScrollUp, KeyModifiers::NONE, lines);
        } else if self.swarm.is_open() {
            self.swarm.pan_by(0.0, -super::flow::cells(lines));
        } else if self.bench_draws_center() {
            self.bench.scroll_by(delta);
        } else if self.log.is_open() && self.detail.view.is_none() {
            self.log.scroll_by(delta);
        } else {
            self.scroll_offset = self.scroll_offset.saturating_add(lines);
        }
    }

    /// [`Self::scroll_up`], down.
    pub fn scroll_down(&mut self, lines: usize) {
        let delta = isize::try_from(lines).unwrap_or(isize::MAX);
        if self.flow.is_open() {
            self.scroll_flow(MouseEventKind::ScrollDown, KeyModifiers::NONE, lines);
        } else if self.swarm.is_open() {
            self.swarm.pan_by(0.0, super::flow::cells(lines));
        } else if self.bench_draws_center() {
            self.bench.scroll_by(delta);
        } else if self.log.is_open() && self.detail.view.is_none() {
            self.log.scroll_by(delta);
        } else {
            self.scroll_offset = self.scroll_offset.saturating_sub(lines);
        }
    }

    /// Keep the selected record inside a list `visible_rows` tall, returning
    /// the first record to show.
    pub fn sync_records_scroll(&mut self, visible_rows: usize) -> usize {
        // On the newest record the highlight follows new ones as they
        // come in, which a list the wheel scrolled does not answer to.
        let (selected, total) = (self.records.selected, self.records.items.len());
        let key = if selected + 1 >= total {
            usize::MAX
        } else {
            selected
        };
        self.records.scroll = self.panels.wheel.place_keyed(
            WheelList::Kernel,
            key,
            (self.records.scroll, selected),
            (visible_rows, total),
        );
        self.records.scroll
    }

    /// Keep the selected sandbox row inside a tree `visible_rows` tall,
    /// returning the first row to show.
    pub fn sync_sandbox_scroll(&mut self, visible_rows: usize) -> usize {
        self.side.sandbox_scroll = self.panels.wheel.place(
            WheelList::Sandbox,
            (self.side.sandbox_scroll, self.sandbox.selected()),
            (visible_rows, self.sandbox.rows().len()),
        );
        self.side.sandbox_scroll
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_info_scroll_stays_inside_its_document() {
        let mut scroll = InfoScroll::default();
        scroll.by(11);
        assert_eq!(scroll.sync(30, 10), 11);
        scroll.by(50);
        assert_eq!(scroll.sync(30, 10), 20, "it stops at the last page");
        scroll.by(-1);
        assert_eq!(scroll.sync(30, 10), 19);
        scroll.by(-30);
        assert_eq!(scroll.sync(30, 10), 0, "never above the top");
        scroll.by(50);
        assert_eq!(scroll.sync(5, 10), 0, "a document that fits");
    }
}
