//! The card of a member of the open channel, open while the pointer is
//! on its name in MEMBERS (`renderer::member_card`): its task, its todos
//! and how much waits in its queue.
//!
//! Only the name's cells on a listed member's first row are the hover
//! target ([`HoverTarget::ChannelMemberName`]); the rest of the row stays
//! [`HoverTarget::ChannelMemberRow`], and both light the row. Section
//! headings, archived members and the programmed rows (the merge runner,
//! the supervisor) have no card. It closes when the pointer leaves the
//! name or the window, when the member leaves the list or scrolls off,
//! and while a modal is open.

use crate::animation::AURA_WIDTH;
use crate::app::{App, HoverTarget, SidePanelTab};
use crate::components::ROW_INSET;
use crate::design::ICON_GAP;
use crate::events::AgentSummary;
use crate::renderer::display_width;
use ratatui::layout::Rect;

/// What a member's first row calls it: the permanent agent it is an
/// instance of, `subagent` for a subagent of none, else its name.
#[must_use]
pub(crate) fn channel_member_label(member: &AgentSummary) -> &str {
    match member.definition.as_deref() {
        Some(definition) => definition,
        None if member.depth > 0 => "subagent",
        None => &member.name,
    }
}

/// Where the card of a member goes: the member, the screen row its name
/// is on, and where MEMBERS' rows were drawn.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MemberCardSpot<'a> {
    pub member: &'a AgentSummary,
    pub row: u16,
    pub rows: Rect,
}

impl App {
    /// The listed member of the open channel whose name is under the cell
    /// (`column`, `row`): after its guides and icon column on its first
    /// row, as wide as the name is drawn.
    pub(in crate::app) fn channel_member_name_at(&self, column: u16, row: u16) -> Option<usize> {
        let index = self.channel_member_row_at(column, row)?;
        let rows = self.channels.member_rows_area?;
        if self.member_line_within(row - rows.y) != Some(0) {
            return None;
        }
        let member = self.card_member(index)?;
        let start = ROW_INSET + member.depth * (AURA_WIDTH + 2) + AURA_WIDTH + ICON_GAP;
        let width = display_width(channel_member_label(member));
        let offset = usize::from(column.checked_sub(rows.x)?);
        let end = (start + width).min(usize::from(rows.width));
        (start..end).contains(&offset).then_some(index)
    }

    /// The member whose card is open: the pointer is on its name, MEMBERS
    /// shows and its row is on screen.
    #[must_use]
    pub(crate) fn hovered_channel_member_card(&self) -> Option<MemberCardSpot<'_>> {
        let Some(HoverTarget::ChannelMemberName(index)) = self.hover() else {
            return None;
        };
        if self.side.tab != SidePanelTab::ChannelMembers {
            return None;
        }
        let member = self.card_member(index)?;
        let rows = self.channels.member_rows_area?;
        let state = &self.channels;
        let mut line = 0;
        for &shown in state.shown_members().iter().skip(state.member_scroll) {
            if shown == index {
                let offset = u16::try_from(line).ok().filter(|&at| at < rows.height)?;
                let row = rows.y + offset;
                return Some(MemberCardSpot { member, row, rows });
            }
            line += self.channel_member_span(shown);
        }
        None
    }

    /// Listed member `index` of the open channel, when it can have a card:
    /// not a programmed row.
    fn card_member(&self, index: usize) -> Option<&AgentSummary> {
        self.channels
            .members()
            .get(index)
            .filter(|member| member.system.is_none())
    }
}
