//! New channels whose repos the session is setting up, off its event
//! loop, before it makes them (`ChannelCommand::RepoSetups`).
//!
//! Each has a row in CHANNELS after the ungrouped channels, where its
//! channel is listed once it is made: a spinner, its slug and `setting
//! up` (`renderer::agents::channels`). The search filters them by slug,
//! as it does channels. The new-channel form refuses their slugs, as the
//! session would. A set-up whose channel is listed already has no row,
//! so the row never shows beside the channel that took its place.

use super::{ChannelRow, ChannelState};
use crate::app::list_search::name_matches;
use crate::app::App;
use crate::events::ChannelSetupView;

impl ChannelState {
    /// The rows of the set-ups shown: those the search keeps whose
    /// channel is not listed yet.
    pub(super) fn setup_rows(&self) -> Vec<ChannelRow> {
        (self.setups.iter().enumerate())
            .filter(|(_, setup)| !self.list.iter().any(|c| c.slug == setup.slug))
            .filter(|(_, setup)| {
                (self.filter.as_deref()).is_none_or(|needle| name_matches(needle, &setup.slug))
            })
            .map(|(at, _)| ChannelRow::Setup(at))
            .collect()
    }
}

impl App {
    /// The session's set-ups under way, oldest first: list their rows.
    pub(in crate::app) fn set_channel_setups(&mut self, setups: Vec<ChannelSetupView>) {
        self.channels.setups = setups;
        self.channels.arrange();
    }

    /// The new channels whose repos are being set up, oldest first.
    #[must_use]
    pub(crate) fn channel_setups(&self) -> &[ChannelSetupView] {
        &self.channels.setups
    }

    /// Whether a repo set-up is under way, so its row's spinner turns.
    #[must_use]
    pub(in crate::app) fn channel_setups_running(&self) -> bool {
        !self.channels.setups.is_empty()
    }
}
