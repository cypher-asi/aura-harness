//! The card of a member of the open channel, open while the pointer is
//! on its code in MEMBERS (`renderer::member_card`): its task, its todos
//! and how much waits in its queue.
//!
//! Only the code's cells at the right end of a listed member's first row
//! are the hover target ([`HoverTarget::ChannelMemberCode`]), underlined
//! as a link while the pointer is on them. The member's name on that row
//! is a link too ([`HoverTarget::ChannelMemberName`]): underlined under
//! the pointer, and a click opens the same card as a dialog over the chat
//! ([`Dialog::MemberCard`], drawn by `renderer::modals::member_card`)
//! instead of the member. The rest of the row stays
//! [`HoverTarget::ChannelMemberRow`], whose click opens the member; all
//! three light the row. Section headings, archived members and the
//! programmed rows (the merge runner, the supervisor) have no card. The
//! hover card closes when the pointer leaves the code or the window, when
//! the member leaves the list or scrolls off, and while a modal is open.

use crate::animation::AURA_WIDTH;
use crate::app::{App, Dialog, HoverTarget, SidePanelTab};
use crate::components::{AgentRowEnd, ROW_INSET};
use crate::events::{AgentSummary, ChannelSummary};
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

/// Where the card of a member goes: the member, the screen row its code
/// is on, and where MEMBERS' rows were drawn.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MemberCardSpot<'a> {
    pub member: &'a AgentSummary,
    pub row: u16,
    pub rows: Rect,
}

impl App {
    /// The code a member's row ends in: its own (`RE36`), or, for an
    /// agent without one, the abbreviation of the permanent agent it is
    /// an instance of.
    #[must_use]
    pub(crate) fn channel_member_code<'a>(&'a self, member: &'a AgentSummary) -> Option<&'a str> {
        if let Some(code) = member.code.as_deref() {
            return Some(code);
        }
        let definition = member.definition.as_deref()?;
        self.definitions()
            .iter()
            .find(|known| known.name == definition)
            .and_then(|known| known.abbreviation.as_deref())
    }

    /// How wide the code column at the right of MEMBERS is: the widest
    /// code of `channel`'s members, those in ARCHIVED too, so the codes
    /// line up.
    #[must_use]
    pub(crate) fn channel_member_code_width(&self, channel: &ChannelSummary) -> usize {
        (channel.members.iter())
            .chain(&channel.archived_members)
            .filter_map(|member| self.channel_member_code(member))
            .map(display_width)
            .max()
            .unwrap_or(0)
    }

    /// The listed member of the open channel whose code is under the cell
    /// (`column`, `row`): on its first row, where the row's end draws the
    /// code ([`AgentRowEnd::code_columns`]).
    pub(in crate::app) fn channel_member_code_at(&self, column: u16, row: u16) -> Option<usize> {
        let index = self.channel_member_row_at(column, row)?;
        let rows = self.channels.member_rows_area?;
        if self.member_line_within(row - rows.y) != Some(0) {
            return None;
        }
        let member = self.card_member(index)?;
        let width = usize::from(rows.width);
        let code = self.channel_member_code(member);
        let column_width = self.channel_member_code_width(self.open_channel()?);
        let end = AgentRowEnd::definition(width, (code, column_width));
        let offset = usize::from(column.checked_sub(rows.x)?);
        end.code_columns(width)?.contains(&offset).then_some(index)
    }

    /// The listed member of the open channel whose name is under the cell
    /// (`column`, `row`): on its first row, from where `tree_row` starts
    /// the name (the inset, `AURA_WIDTH + 2` columns of guides per level,
    /// the icon column and a blank) for the name's width, short of the
    /// row's end. A click there opens its card as a modal
    /// ([`Self::open_member_card`]). Only a member with a card has one.
    pub(in crate::app) fn channel_member_name_at(&self, column: u16, row: u16) -> Option<usize> {
        let index = self.channel_member_row_at(column, row)?;
        let rows = self.channels.member_rows_area?;
        if self.member_line_within(row - rows.y) != Some(0) {
            return None;
        }
        let member = self.card_member(index)?;
        let width = usize::from(rows.width);
        let code = self.channel_member_code(member);
        let column_width = self.channel_member_code_width(self.open_channel()?);
        let end = AgentRowEnd::definition(width, (code, column_width));
        let end_start = width.saturating_sub(display_width(&end.text(false)));
        let start = ROW_INSET + member.depth * (AURA_WIDTH + 2) + AURA_WIDTH + 1;
        let stop = (start + display_width(channel_member_label(member))).min(end_start);
        let offset = usize::from(column.checked_sub(rows.x)?);
        (start..stop).contains(&offset).then_some(index)
    }

    /// The member whose card is open: the pointer is on its code, MEMBERS
    /// shows and its row is on screen.
    #[must_use]
    pub(crate) fn hovered_channel_member_card(&self) -> Option<MemberCardSpot<'_>> {
        let Some(HoverTarget::ChannelMemberCode(index)) = self.hover() else {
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

    /// Open the card of listed member `index` of the open channel as a
    /// dialog over the chat ([`Dialog::MemberCard`]), kept by the member's
    /// id. A member that can't have a card opens nothing.
    pub(in crate::app) fn open_member_card(&mut self, index: usize) {
        let Some(id) = self.card_member(index).map(|member| member.id.clone()) else {
            return;
        };
        self.open_dialog(Dialog::MemberCard);
        self.modals.member_card = Some(id);
    }

    /// The member whose card the member card dialog shows, while it is
    /// open and the open channel still lists it.
    #[must_use]
    pub(crate) fn member_card_member(&self) -> Option<&AgentSummary> {
        if self.dialog() != Some(Dialog::MemberCard) {
            return None;
        }
        let id = self.modals.member_card.as_deref()?;
        self.channels
            .members()
            .iter()
            .find(|member| member.id == id && member.system.is_none())
    }
}
