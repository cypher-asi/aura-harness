//! The ARCHIVE section at the bottom of MEMBERS: the open channel's
//! members archived once their task was done, the newest last.
//!
//! MEMBERS' rows are indices: the members shown, by their index into the
//! channel's members (see `fold`), then, once a member is archived, the
//! ARCHIVE header at the index just past the members, and each archived
//! member after it. The header is drawn but never highlighted, and an
//! archived member has no subagents to fold.

use super::ChannelState;
use crate::app::App;
use crate::events::AgentSummary;
use std::ops::Range;

impl ChannelState {
    /// Archived members of the open channel: none with no channel open.
    pub(super) fn archived_members(&self) -> &[AgentSummary] {
        self.open_channel()
            .map_or(&[], |channel| channel.archived_members.as_slice())
    }

    /// Index of the ARCHIVE header, `None` with no member archived.
    pub(super) fn archive_header(&self) -> Option<usize> {
        (!self.archived_members().is_empty()).then(|| self.members().len())
    }

    /// The indices of the ARCHIVE header and the archived members after
    /// it; empty with no member archived.
    pub(super) fn archive_rows(&self) -> Range<usize> {
        self.archive_header().map_or(0..0, |header| {
            header..header + 1 + self.archived_members().len()
        })
    }

    /// The member at index `index` of MEMBERS: one of the channel's
    /// members, else one archived; `None` for the header.
    pub(super) fn member_at(&self, index: usize) -> Option<&AgentSummary> {
        let members = self.members();
        members.get(index).or_else(|| {
            let archived = index.checked_sub(members.len() + 1)?;
            self.archived_members().get(archived)
        })
    }
}

impl App {
    /// Index of the ARCHIVE header on MEMBERS, `None` with no member
    /// archived.
    #[must_use]
    pub(crate) fn channel_archive_header(&self) -> Option<usize> {
        self.channels.archive_header()
    }

    /// The open channel's member at index `index` of MEMBERS, archived
    /// or not; `None` for the ARCHIVE header.
    #[must_use]
    pub(crate) fn channel_member_at(&self, index: usize) -> Option<&AgentSummary> {
        self.channels.member_at(index)
    }
}
