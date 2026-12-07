//! The open channel's INFO side tab: its sections, each under a heading
//! that folds it, as MEMBERS' ACTIVE and ARCHIVED fold. The wheel scrolls
//! it a row a notch; a click on a heading folds or opens its section, and
//! each channel remembers which are folded (see `folds`). A click on the
//! project's repo link, or the arrow at its right end, opens the repo on
//! GitHub in the browser.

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
    /// The project's repo link on screen this frame, if any
    repo: Option<InfoRepoSpot>,
    edit: Option<Rect>,
}

/// Where INFO drew the link to the project's repo on GitHub: its
/// `owner/name`, the arrow at the row's right end when it fit, and the
/// page both open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InfoRepoSpot {
    /// The cells of the link's text
    pub link: Rect,
    /// The cells of the arrow button
    pub arrow: Option<Rect>,
    /// `https://github.com/owner/name`
    pub url: String,
}

impl InfoState {
    /// Start a channel at its top.
    pub(super) fn reset(&mut self) {
        self.scroll = InfoScroll::default();
        self.headings.clear();
        self.repo = None;
        self.edit = None;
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

    /// The visible cells of the edit action, independent of the link's scroll position.
    pub(crate) fn set_channel_info_edit(&mut self, edit: Option<Rect>) {
        self.channels.info.edit = edit;
    }

    /// Record where INFO drew the link to the project's repo this frame;
    /// none while it is not on screen.
    pub(crate) fn set_channel_info_repo(&mut self, repo: Option<InfoRepoSpot>) {
        self.channels.info.repo = repo;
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

    /// The part of the repo link drawn at a screen cell: its arrow, then
    /// its text.
    fn channel_info_repo_at(&self, column: u16, row: u16) -> Option<HoverTarget> {
        if contains(self.channels.info.edit, column, row) {
            return Some(HoverTarget::ChannelInfoRepoEdit);
        }
        let spot = self.channels.info.repo.as_ref()?;
        if contains(spot.arrow, column, row) {
            Some(HoverTarget::ChannelInfoRepoArrow)
        } else if contains(Some(spot.link), column, row) {
            Some(HoverTarget::ChannelInfoRepoLink)
        } else {
            None
        }
    }

    /// A click on INFO: on the repo link or its arrow, open the repo's
    /// page in the browser; on a heading, fold or open its section.
    pub(in crate::app) fn click_channel_info(&mut self, column: u16, row: u16) {
        if self.channel_info_repo_at(column, row) == Some(HoverTarget::ChannelInfoRepoEdit) {
            use crate::app::form_modal::{FormKind, RepositoryForm};
            if let Some(channel) = self.open_channel() {
                if let Some(slug) = channel.project.as_ref().and_then(|p| p.github.as_deref()) {
                    let form = RepositoryForm::new(&channel.id, slug);
                    self.open_form_dialog(FormKind::Repository(form));
                }
            }
            return;
        }
        if self.channel_info_repo_at(column, row).is_some() {
            if let Some(url) = self.channels.info.repo.as_ref().map(|s| s.url.clone()) {
                self.open_link(&url);
            }
            return;
        }
        if let Some(section) = self.channel_info_heading_at(column, row) {
            self.toggle_channel_info(section);
        }
    }

    /// What the pointer lights on INFO at a screen cell: the repo link's
    /// arrow or text, or a heading.
    pub(in crate::app) fn hovered_channel_info(
        &self,
        column: u16,
        row: u16,
    ) -> Option<HoverTarget> {
        self.channel_info_repo_at(column, row).or_else(|| {
            self.channel_info_heading_at(column, row)
                .map(HoverTarget::ChannelInfoHeading)
        })
    }
}
