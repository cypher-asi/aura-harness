//! The open channel's INFO side tab: its sections, each under a heading
//! that folds it, as MEMBERS' ACTIVE and ARCHIVED fold. The wheel scrolls
//! it a row a notch; a click on a heading folds or opens its section, and
//! each channel remembers which are folded (see `folds`).

use super::folds::{DayList, InfoSection};
use crate::app::scroll::InfoScroll;
use crate::app::{contains, App, HoverTarget};
use chrono::NaiveDate;
use ratatui::layout::Rect;

/// Where INFO is scrolled, and where it drew its headings.
#[derive(Debug, Default)]
pub(crate) struct InfoState {
    /// How far it is scrolled, in rows
    scroll: InfoScroll,
    /// Each heading on screen this frame, with the rows it took
    headings: Vec<(InfoSection, Rect)>,
}

impl InfoState {
    /// Start a channel at its top.
    pub(super) fn reset(&mut self) {
        self.scroll = InfoScroll::default();
        self.headings.clear();
    }

    pub(super) fn forget_area(&mut self) {
        self.headings.clear();
    }
}

impl App {
    /// Keep the INFO side tab's scroll inside its `total` rows shown
    /// `visible` at a time, returning the first row to show.
    pub(crate) fn sync_channel_info_scroll(&mut self, total: usize, visible: usize) -> usize {
        self.channels.info.scroll.sync(total, visible)
    }

    /// Scroll the INFO side tab by `delta` rows, as the wheel does.
    pub(in crate::app) fn scroll_channel_info(&mut self, delta: isize) {
        self.channels.info.scroll.by(delta);
    }

    /// Record where INFO drew each heading this frame.
    pub(crate) fn set_channel_info_headings(&mut self, headings: Vec<(InfoSection, Rect)>) {
        self.channels.info.headings = headings;
    }

    /// Whether the open channel's INFO section `section` is open. It is,
    /// with no channel open.
    #[must_use]
    pub(crate) fn channel_info_open(&self, section: InfoSection) -> bool {
        self.channels
            .open
            .as_deref()
            .is_none_or(|id| self.channels.folds.info_open(id, section))
    }

    /// Fold the open channel's INFO section `section`, or open it.
    pub(crate) fn toggle_channel_info(&mut self, section: InfoSection) {
        if let Some(id) = self.channels.open.as_deref() {
            self.channels.folds.toggle_info(id, section);
        }
    }

    /// Whether the open channel's day `day` of `list` is open. It is,
    /// with no channel open.
    #[must_use]
    pub(crate) fn channel_day_open(&self, list: DayList, day: Option<NaiveDate>) -> bool {
        self.channels
            .open
            .as_deref()
            .is_none_or(|id| self.channels.folds.day_open(id, list, day))
    }

    /// Fold the open channel's day `day` of `list`, or open it.
    pub(crate) fn toggle_channel_day(&mut self, list: DayList, day: Option<NaiveDate>) {
        if let Some(id) = self.channels.open.as_deref() {
            self.channels.folds.toggle_day(id, list, day);
        }
    }

    /// The INFO heading drawn at a screen cell, if any.
    fn channel_info_heading_at(&self, column: u16, row: u16) -> Option<InfoSection> {
        self.channels
            .info
            .headings
            .iter()
            .find(|(_, area)| contains(Some(*area), column, row))
            .map(|(section, _)| *section)
    }

    /// A click on INFO: on a heading, fold or open its section.
    pub(in crate::app) fn click_channel_info(&mut self, column: u16, row: u16) {
        if let Some(section) = self.channel_info_heading_at(column, row) {
            self.toggle_channel_info(section);
        }
    }

    /// What the pointer lights on INFO at a screen cell: a heading.
    pub(in crate::app) fn hovered_channel_info(
        &self,
        column: u16,
        row: u16,
    ) -> Option<HoverTarget> {
        self.channel_info_heading_at(column, row)
            .map(HoverTarget::ChannelInfoHeading)
    }
}
