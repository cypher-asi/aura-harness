//! The open channel's side panel: the MEMBERS tab, and which tab a
//! channel opens on. QUEUE is `queue`'s, INFO `info`'s, HISTORY
//! `history`'s.
//! MEMBERS shows each member's subagents under it, and folds it over
//! them on a click on its chevron (see `fold`), and lists
//! the members archived once their task was done below them (see
//! `archive`).

use super::{fold, ChannelState};
use crate::animation::AURA_WIDTH;
use crate::app::wheel_views::WheelList;
use crate::app::{contains, App, SidePanelTab};
use crate::components::ROW_INSET;
use ratatui::layout::Rect;

/// Rows each member takes on the MEMBERS side tab: its name, then what it
/// works on.
pub(crate) const CHANNEL_MEMBER_ROWS: usize = 2;

impl ChannelState {
    /// Keep `tab`, just shown in an open channel, as the one channels
    /// open on. It lasts while the app runs: leaving CHANNELS and coming
    /// back, or switching channels, shows it again.
    pub(in crate::app) fn pick_side_tab(&mut self, tab: SidePanelTab) {
        self.side_tab_picked = Some(tab);
    }

    /// The side tab a channel opens on: the one last picked in a channel,
    /// else MEMBERS.
    pub(in crate::app) fn side_tab_to_open(&self) -> SidePanelTab {
        self.side_tab_picked.unwrap_or(SidePanelTab::ChannelMembers)
    }

    /// Who the MEMBERS highlight is on, for keeping it there while
    /// subagents come and go above it: the highlighted member's id, then
    /// the ids of the members it is under, the nearest first, so the
    /// highlight on a subagent that finished goes to its member.
    pub(super) fn highlight_keys(&self) -> Vec<String> {
        let at = self.member_selected;
        let Some(member) = self.member_at(at) else {
            return Vec::new();
        };
        let mut keys = vec![member.id.clone()];
        if at < self.members().len() {
            keys.extend(fold::ids_above(self.members(), at).into_iter().rev());
        }
        keys
    }

    /// Index of the first of `keys` ([`Self::highlight_keys`]) still a
    /// member of the open channel.
    pub(super) fn first_member_of(&self, keys: &[String]) -> Option<usize> {
        keys.iter().find_map(|id| self.member_index(id))
    }
}

impl App {
    /// Highlighted member of the MEMBERS side tab: an index into the open
    /// channel's members, always one that is shown, or past them an
    /// archived member (see `archive`).
    #[cfg(test)]
    #[must_use]
    pub(crate) const fn selected_channel_member(&self) -> usize {
        self.channels.member_selected
    }

    /// The open channel's MEMBERS rows: the ACTIVE header, the members
    /// shown while it is open, then the ARCHIVED header and, while that
    /// section is open, the archived members (see `archive`).
    #[must_use]
    pub(crate) fn shown_channel_members(&self) -> Vec<usize> {
        self.channels.shown_members()
    }

    /// Whether member `index` of the open channel has subagents, and
    /// whether it is folded over them.
    #[must_use]
    pub(crate) fn channel_member_fold(&self, index: usize) -> Option<bool> {
        let members = self.channels.members();
        fold::has_subagents(members, index)
            .then(|| fold::is_folded(members, &self.channels.folded_members, index))
    }

    /// Whether a subagent folded under member `index` is working.
    #[must_use]
    pub(crate) fn channel_member_hides_working(&self, index: usize) -> bool {
        fold::hides_working(
            self.channels.members(),
            &self.channels.folded_members,
            index,
            |member| self.agent_thinking(member),
        )
    }

    /// The member shown for member `index`: itself, or the folded member
    /// it is hidden under.
    #[must_use]
    pub(crate) fn shown_channel_member_of(&self, index: usize) -> usize {
        fold::shown_member_of(
            self.channels.members(),
            &self.channels.folded_members,
            index,
        )
    }

    /// Grid rows MEMBERS index `index` takes: a group heading is one, a
    /// member is [`CHANNEL_MEMBER_ROWS`].
    pub(crate) fn channel_member_span(&self, index: usize) -> usize {
        if self.channels.section_header(index) {
            1
        } else {
            CHANNEL_MEMBER_ROWS
        }
    }

    /// MEMBERS' rows as drawn last frame, and the grid row of the list on
    /// its top row.
    pub(in crate::app) fn channel_members_view(&self) -> (Option<Rect>, usize) {
        let state = &self.channels;
        let first = state
            .shown_members()
            .iter()
            .take(state.member_scroll)
            .map(|&index| self.channel_member_span(index))
            .sum();
        (state.member_rows_area, first)
    }

    /// Keep the highlighted member among the `visible_members` that fit,
    /// returning the first shown row to draw.
    pub(crate) fn sync_channel_members_scroll(&mut self, visible_members: usize) -> usize {
        let shown = self.channels.shown_members();
        let selected = self.channels.member_selected;
        let row = shown.iter().position(|&i| i == selected).unwrap_or(0);
        let state = &mut self.channels;
        // Keyed by the member, not its row, which folding moves.
        state.member_scroll = self.panels.wheel.place_keyed(
            WheelList::ChannelMembers,
            selected,
            (state.member_scroll, row),
            (visible_members, shown.len()),
        );
        state.member_scroll
    }

    /// Record where the MEMBERS side tab's rows were drawn this frame.
    pub(crate) fn set_channel_member_rows_area(&mut self, area: Rect) {
        self.channels.member_rows_area = Some(area);
    }

    /// Drop where the MEMBERS side tab's rows were drawn, for a frame
    /// that may not draw them.
    pub(in crate::app) fn forget_channel_member_rows(&mut self) {
        self.channels.member_rows_area = None;
    }

    /// Member of the MEMBERS side tab drawn at a screen cell, on either of
    /// its rows, or a section header.
    pub(in crate::app) fn channel_member_row_at(&self, column: u16, row: u16) -> Option<usize> {
        let state = &self.channels;
        let rows = state
            .member_rows_area
            .filter(|&rows| contains(Some(rows), column, row))?;
        let offset = usize::from(row - rows.y);
        let mut line = 0;
        for &index in state.shown_members().iter().skip(state.member_scroll) {
            let height = self.channel_member_span(index);
            if offset < line + height {
                return Some(index);
            }
            line += height;
        }
        None
    }

    /// Which line of the member at grid offset `offset` that is: `0` is
    /// its name, or the heading.
    pub(super) fn member_line_within(&self, offset: u16) -> Option<usize> {
        let state = &self.channels;
        let offset = usize::from(offset);
        let mut line = 0;
        for &index in state.shown_members().iter().skip(state.member_scroll) {
            let height = self.channel_member_span(index);
            if offset < line + height {
                return Some(offset - line);
            }
            line += height;
        }
        None
    }

    /// Member whose fold marker is at a screen cell: the `▸` or `▾` of a
    /// member with subagents, drawn as `tree_row` lays the icon column
    /// out, after the row's inset and `AURA_WIDTH + 2` columns of guides
    /// per level, on its name row. The rest of the icon column counts too.
    fn channel_fold_marker_at(&self, column: u16, row: u16) -> Option<usize> {
        let index = self.channel_member_row_at(column, row)?;
        let rows = self.channels.member_rows_area?;
        let name_row = self.member_line_within(row - rows.y) == Some(0);
        let depth = self.channels.members().get(index)?.depth;
        let start = ROW_INSET + depth * (AURA_WIDTH + 2);
        let offset = usize::from(column.checked_sub(rows.x)?);
        (name_row && self.channel_member_fold(index).is_some())
            .then_some(index)
            .filter(|_| (start..=start + AURA_WIDTH).contains(&offset))
    }

    /// Highlight member `index`, unfolding the members above it so it
    /// shows. An index past the members highlights that archived member,
    /// the last one past them all.
    /// Opening a member's chat is [`Self::open_channel_member`]'s.
    pub(in crate::app) fn select_channel_member(&mut self, index: usize) {
        if index >= self.channels.members().len() {
            self.channels.set_member_selected(index);
            return;
        }
        for id in fold::ids_above(self.channels.members(), index) {
            self.channels.folded_members.remove(&id);
        }
        self.channels.set_member_selected(index);
    }

    /// Fold member `index` over its subagents, or unfold it. A highlight
    /// on one of the rows it hides moves to it.
    pub(in crate::app) fn toggle_channel_member(&mut self, index: usize) {
        let Some(folded) = self.channel_member_fold(index) else {
            return;
        };
        self.set_channel_member_folded(index, !folded);
    }

    /// Fold member `index` (`folded`) or unfold it, when it has subagents.
    fn set_channel_member_folded(&mut self, index: usize, folded: bool) {
        let Some(id) = self.channels.members().get(index).map(|m| m.id.clone()) else {
            return;
        };
        if self.channel_member_fold(index).is_none() {
            return;
        }
        if folded {
            self.channels.folded_members.insert(id);
        } else {
            self.channels.folded_members.remove(&id);
        }
        let selected = self.channels.member_selected;
        self.channels.set_member_selected(selected);
    }

    /// Clicking a member's fold marker folds or opens it; clicking its
    /// code opens its card as a modal over the chat; clicking it
    /// elsewhere, its name (the title of its task) too, highlights it and
    /// opens its chat, or the channel's on the coordinator's row, as every
    /// other place that names the member does.
    pub(in crate::app) fn click_channel_member(&mut self, column: u16, row: u16) {
        if let Some(index) = self.channel_fold_marker_at(column, row) {
            self.toggle_channel_member(index);
        } else if let Some(index) = self.channel_member_code_at(column, row) {
            self.open_member_card(index);
        } else if let Some(index) = self.channel_member_row_at(column, row) {
            if self.channels.section_header(index) {
                self.toggle_channel_section(index);
            } else {
                self.open_channel_member(index);
            }
        }
    }
}
