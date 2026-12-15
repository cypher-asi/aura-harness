//! The ACTIVE and ARCHIVED sections of MEMBERS. ACTIVE heads the members
//! at work and starts open. ARCHIVED, below them, lists the members
//! archived once their task was done under the day each was archived,
//! the newest day first, and starts folded; each day folds too, and
//! starts open. Each channel remembers which of its sections and days is
//! open.
//!
//! MEMBERS' rows are indices: [`ACTIVE_HEADER`], then the members shown
//! while ACTIVE is open, by their index into the channel's members (see
//! `fold`), then, once a member is archived, the ARCHIVED header at the
//! index just past the members, and, while that section is open, each
//! day's heading ([`DAY_HEADERS`] and on, the newest day first), then,
//! while that day is open, its archived members, by the index past the
//! ARCHIVED header of their place among the archived. A header is no
//! member, and an archived member has no subagents to fold.

use super::folds::DayList;
use super::ChannelState;
use crate::app::days::day_of;
use crate::app::wheel_views::WheelList;
use crate::app::App;
use crate::events::AgentSummary;
use chrono::NaiveDate;

/// Index of the ACTIVE header on MEMBERS. Not a member, and past every
/// member index.
pub(super) const ACTIVE_HEADER: usize = usize::MAX;

/// Index of the heading of ARCHIVED's newest day on MEMBERS; the next
/// day's is one more, and so on. Not a member, and past every member
/// index.
pub(super) const DAY_HEADERS: usize = usize::MAX / 2;

impl ChannelState {
    /// Archived members of the open channel: none with no channel open.
    pub(super) fn archived_members(&self) -> &[AgentSummary] {
        self.open_channel()
            .map_or(&[], |channel| channel.archived_members.as_slice())
    }

    /// Index of the ARCHIVED header, `None` with no member archived.
    pub(super) fn archive_header(&self) -> Option<usize> {
        (!self.archived_members().is_empty()).then(|| self.members().len())
    }

    /// Whether the open channel's ARCHIVED section is open.
    fn archive_open(&self) -> bool {
        self.open
            .as_ref()
            .is_some_and(|id| self.archive_open.contains(id))
    }

    /// The days members were archived on, the newest first, each with its
    /// archived members by their place among them, the latest archived
    /// first. Members archived at no known time come last.
    fn archive_days(&self) -> Vec<(Option<NaiveDate>, Vec<usize>)> {
        let archived = self.archived_members();
        let mut order: Vec<usize> = (0..archived.len()).collect();
        order.sort_by_key(|&at| std::cmp::Reverse(archived[at].archived_at_ms));
        let mut days: Vec<(Option<NaiveDate>, Vec<usize>)> = Vec::new();
        for at in order {
            let day = day_of(archived[at].archived_at_ms);
            match days.last_mut() {
                Some((last, members)) if *last == day => members.push(at),
                _ => days.push((day, vec![at])),
            }
        }
        days
    }

    /// Whether the open channel's archived day `day` is open.
    fn archive_day_open(&self, day: Option<NaiveDate>) -> bool {
        self.open
            .as_deref()
            .is_none_or(|id| self.folds.day_open(id, DayList::Archived, day))
    }

    /// The day whose heading is at `index` of MEMBERS, if it is one.
    pub(super) fn archive_day_at(&self, index: usize) -> Option<Option<NaiveDate>> {
        let nth = index.checked_sub(DAY_HEADERS)?;
        self.archive_days().get(nth).map(|(day, _)| *day)
    }

    /// The ARCHIVED header, and while the section is open each day's
    /// heading, then its archived members while that day is open; empty
    /// with no member archived.
    pub(super) fn archive_rows(&self) -> Vec<usize> {
        let Some(header) = self.archive_header() else {
            return Vec::new();
        };
        let mut rows = vec![header];
        if !self.archive_open() {
            return rows;
        }
        for (nth, (day, members)) in self.archive_days().into_iter().enumerate() {
            rows.push(DAY_HEADERS + nth);
            if self.archive_day_open(day) {
                rows.extend(members.into_iter().map(|at| header + 1 + at));
            }
        }
        rows
    }

    /// The member at index `index` of MEMBERS: one of the channel's
    /// members, else one archived; `None` for either header.
    pub(super) fn member_at(&self, index: usize) -> Option<&AgentSummary> {
        if index == ACTIVE_HEADER {
            return None;
        }
        let members = self.members();
        members.get(index).or_else(|| {
            let archived = index.checked_sub(members.len() + 1)?;
            self.archived_members().get(archived)
        })
    }

    /// The index of MEMBERS that [`Self::member_at`] reads as the member
    /// with id `id`: its place among the channel's members, else past
    /// the ARCHIVED header its place among the archived. `None` for an
    /// agent that is no member of the open channel.
    pub(super) fn member_index(&self, id: &str) -> Option<usize> {
        let members = self.members();
        members
            .iter()
            .position(|member| member.id == id)
            .or_else(|| {
                let at = self.archived_members().iter().position(|m| m.id == id)?;
                Some(members.len() + 1 + at)
            })
    }

    /// Whether `index` is the ACTIVE or ARCHIVED header, or the heading
    /// of an archived day.
    pub(super) fn section_header(&self, index: usize) -> bool {
        index == ACTIVE_HEADER
            || self.archive_header() == Some(index)
            || self.archive_day_at(index).is_some()
    }

    /// Fold or open the section or archived day whose header is `index`,
    /// for the open channel.
    pub(super) fn toggle_section(&mut self, index: usize) {
        let Some(id) = self.open.clone() else {
            return;
        };
        if let Some(day) = self.archive_day_at(index) {
            self.folds.toggle_day(&id, DayList::Archived, day);
            return;
        }
        let set = if index == ACTIVE_HEADER {
            &mut self.active_folded
        } else if self.archive_header() == Some(index) {
            &mut self.archive_open
        } else {
            return;
        };
        if !set.remove(&id) {
            set.insert(id);
        }
    }
}

impl App {
    /// Index of the ACTIVE header on MEMBERS.
    #[must_use]
    pub(crate) const fn channel_active_header(&self) -> usize {
        ACTIVE_HEADER
    }

    /// Index of the ARCHIVED header on MEMBERS, `None` with no member
    /// archived.
    #[must_use]
    pub(crate) fn channel_archive_header(&self) -> Option<usize> {
        self.channels.archive_header()
    }

    /// Whether the open channel's ACTIVE section is open.
    #[must_use]
    pub(crate) fn channel_active_open(&self) -> bool {
        self.channels.active_open()
    }

    /// Whether the open channel's ARCHIVED section is open.
    #[must_use]
    pub(crate) fn channel_archive_open(&self) -> bool {
        self.channels.archive_open()
    }

    /// The archived day whose heading is at index `index` of MEMBERS;
    /// `None` when `index` is no day's heading.
    #[must_use]
    pub(crate) fn channel_archive_day_at(&self, index: usize) -> Option<Option<NaiveDate>> {
        self.channels.archive_day_at(index)
    }

    /// The open channel's member at index `index` of MEMBERS, archived
    /// or not; `None` for either header.
    #[must_use]
    pub(crate) fn channel_member_at(&self, index: usize) -> Option<&AgentSummary> {
        self.channels.member_at(index)
    }

    /// The index of MEMBERS of the open channel's member `id`, archived or
    /// not, as [`Self::open_channel_member`] takes it; `None` for an agent
    /// that is no member, or with no channel open.
    #[must_use]
    pub(crate) fn channel_member_index(&self, id: &str) -> Option<usize> {
        self.channels.member_index(id)
    }

    /// Fold or open the ACTIVE section (`archived` false) or ARCHIVED.
    #[cfg(test)]
    pub(crate) fn toggle_members_section(&mut self, archived: bool) {
        let index = if archived {
            self.channels.archive_header().unwrap_or(ACTIVE_HEADER)
        } else {
            ACTIVE_HEADER
        };
        self.toggle_channel_section(index);
    }

    /// Fold or open the MEMBERS section or archived day whose header is
    /// `index`, leaving the list where it is: the rows above the header
    /// stay put even when the highlight is a member the fold hides or
    /// shows, until the highlight moves (see `wheel_views`).
    pub(in crate::app) fn toggle_channel_section(&mut self, index: usize) {
        self.channels.toggle_section(index);
        self.panels.wheel.detach(WheelList::ChannelMembers);
    }
}
