//! Which day groups and INFO sections of each channel's side panel are
//! folded. Each channel remembers its own, as MEMBERS remembers whether
//! ACTIVE and ARCHIVED are open, and everything starts open.

use chrono::NaiveDate;
use std::collections::HashSet;

/// A list of the channel side panel that groups its rows by day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum DayList {
    /// QUEUE's merges, by the day they last changed
    Queue,
    /// HISTORY's messages, by the day they were sent
    History,
    /// MEMBERS' archived members, by the day they were archived
    Archived,
}

/// A section of a channel's INFO, each under its own foldable heading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum InfoSection {
    Channel,
    Coordinator,
    Project,
    /// Where the members the channel starts run (AGENTS RUN)
    Placement,
}

impl InfoSection {
    /// Every section, top to bottom. The members are not one: the
    /// MEMBERS tab lists them.
    pub(crate) const ALL: [Self; 4] = [
        Self::Channel,
        Self::Coordinator,
        Self::Project,
        Self::Placement,
    ];

    /// What its heading reads.
    pub(crate) const fn title(self) -> &'static str {
        match self {
            Self::Channel => "CHANNEL",
            Self::Coordinator => "COORDINATOR",
            Self::Project => "PROJECT",
            Self::Placement => "AGENTS RUN",
        }
    }
}

/// The folded day groups and INFO sections, by channel id.
#[derive(Debug, Default)]
pub(crate) struct SectionFolds {
    days: HashSet<(String, DayList, Option<NaiveDate>)>,
    info: HashSet<(String, InfoSection)>,
}

impl SectionFolds {
    /// Whether channel `channel`'s day `day` of `list` is open.
    pub(crate) fn day_open(&self, channel: &str, list: DayList, day: Option<NaiveDate>) -> bool {
        !self.days.contains(&(channel.to_owned(), list, day))
    }

    /// Fold channel `channel`'s day `day` of `list`, or open it.
    pub(crate) fn toggle_day(&mut self, channel: &str, list: DayList, day: Option<NaiveDate>) {
        let key = (channel.to_owned(), list, day);
        if !self.days.remove(&key) {
            self.days.insert(key);
        }
    }

    /// Whether channel `channel`'s INFO section `section` is open.
    pub(crate) fn info_open(&self, channel: &str, section: InfoSection) -> bool {
        !self.info.contains(&(channel.to_owned(), section))
    }

    /// Fold channel `channel`'s INFO section `section`, or open it.
    pub(crate) fn toggle_info(&mut self, channel: &str, section: InfoSection) {
        let key = (channel.to_owned(), section);
        if !self.info.remove(&key) {
            self.info.insert(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_start_open_and_are_kept_per_channel() {
        let mut folds = SectionFolds::default();
        let day = NaiveDate::from_ymd_opt(2026, 9, 16);
        assert!(folds.day_open("c1", DayList::Queue, day));
        folds.toggle_day("c1", DayList::Queue, day);
        assert!(!folds.day_open("c1", DayList::Queue, day));
        assert!(folds.day_open("c2", DayList::Queue, day), "another channel");
        assert!(folds.day_open("c1", DayList::History, day), "another list");
        folds.toggle_day("c1", DayList::Queue, day);
        assert!(folds.day_open("c1", DayList::Queue, day));

        assert!(folds.info_open("c1", InfoSection::Coordinator));
        folds.toggle_info("c1", InfoSection::Coordinator);
        assert!(!folds.info_open("c1", InfoSection::Coordinator));
        assert!(folds.info_open("c2", InfoSection::Coordinator));
        assert!(folds.info_open("c1", InfoSection::Project));
    }
}
