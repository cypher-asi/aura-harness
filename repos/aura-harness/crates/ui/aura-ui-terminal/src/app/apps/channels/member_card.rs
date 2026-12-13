//! The card of a member of the open channel, open while the pointer is
//! on its code in MEMBERS (`renderer::member_card`): its task, its todos
//! and how much waits in its queue.
//!
//! Only the code's cells at the right end of a listed member's first row
//! are the hover target ([`HoverTarget::ChannelMemberCode`]), underlined
//! as a link while the pointer is on them, and a click on them opens the
//! same card as a dialog over the chat ([`Dialog::MemberCard`], drawn by
//! `renderer::modals::member_card`). The rest of the row, its name (the
//! title of the member's task) included, stays
//! [`HoverTarget::ChannelMemberRow`], whose click opens the member as a
//! click on that member anywhere else does; both light the row. Section
//! headings, archived members and the programmed rows (the merge runner,
//! the supervisor) have no card. The hover card closes when the pointer
//! leaves the code or the window, when the member leaves the list or
//! scrolls off, and while a modal is open.

use crate::app::{App, Dialog, HoverTarget, SidePanelTab};
use crate::components::AgentRowEnd;
use crate::events::{AgentSummary, ChannelSummary};
use crate::member_card::shown_title;
use crate::renderer::display_width;
use ratatui::layout::Rect;

/// What kind of agent a member is: the permanent agent it is an instance
/// of, `subagent` for a subagent of none, else its name.
#[must_use]
pub(crate) fn channel_member_label(member: &AgentSummary) -> &str {
    match member.definition.as_deref() {
        Some(definition) => definition,
        None if member.depth > 0 => "subagent",
        None => &member.name,
    }
}

/// What a member's first row in MEMBERS calls it, beside its code: the
/// title of the task it works on or last finished
/// ([`shown_title`]), which says more than the kind of agent its code
/// already names; else, as for a member still starting,
/// [`channel_member_label`]. A programmed row keeps its name: its title
/// says how it stands, which its second row shows.
#[must_use]
pub(crate) fn channel_member_row_name(member: &AgentSummary) -> &str {
    if member.system.is_some() {
        return channel_member_label(member);
    }
    shown_title(member).map_or_else(|| channel_member_label(member), |(title, _)| title)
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
    /// code ([`AgentRowEnd::code_columns`]). A click there opens its card
    /// as a modal ([`Self::open_member_card`]).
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

    /// Only the hosted sidebar shows a chip, and never on a system row.
    pub(crate) fn member_runpod_label(&self, member: &AgentSummary) -> Option<String> {
        if !self.front_end_draws_icons() || member.system.is_some() {
            return None;
        }
        self.runpod_label(&member.id)
    }

    /// The chip is the first glyph after the placement column's leading space.
    pub(in crate::app) fn channel_member_chip_at(&self, column: u16, row: u16) -> Option<usize> {
        let index = self.channel_member_row_at(column, row)?;
        let rows = self.channels.member_rows_area?;
        if self.member_line_within(row - rows.y) != Some(0) {
            return None;
        }
        let member = self.card_member(index)?;
        self.member_runpod_label(member)?;
        let width = usize::from(rows.width);
        let code = self.channel_member_code(member);
        let column_width = self.channel_member_code_width(self.open_channel()?);
        let end = AgentRowEnd::definition(width, (code, column_width)).with_cloud(true);
        let start = width.checked_sub(display_width(&end.text(false)))?;
        let chip = start + display_width(&end.code_pad()) + 1;
        (usize::from(column.checked_sub(rows.x)?) == chip).then_some(index)
    }

    /// The member whose card is open: the pointer is on its code, MEMBERS
    /// shows and its row is on screen.
    #[must_use]
    pub(crate) fn hovered_channel_member_card(&self) -> Option<MemberCardSpot<'_>> {
        let Some(HoverTarget::ChannelMemberCode(index)) = self.hover() else {
            return None;
        };
        self.member_card_spot(index)
    }

    /// Anchor either hover popup to the visible member, never a folded row.
    pub(crate) fn member_card_spot(&self, index: usize) -> Option<MemberCardSpot<'_>> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::ProgrammedAgent;
    use crate::member_card::MemberTaskView;

    /// `rust-engineer #770`, `RUS770`, as the registry names a member it
    /// spawns, with nothing to say what it works on.
    fn spawned() -> AgentSummary {
        AgentSummary {
            id: "m1".into(),
            name: "rust-engineer #770".into(),
            code: Some("RUS770".into()),
            definition: Some("rust-engineer".into()),
            ..AgentSummary::default()
        }
    }

    /// [`spawned`] handed a task titled `task` (finished when `done`),
    /// with its own `title` and `subtitle`.
    fn titled(
        task: Option<(&str, bool)>,
        title: Option<&str>,
        subtitle: Option<&str>,
    ) -> AgentSummary {
        AgentSummary {
            task: task.map(|(title, done)| MemberTaskView {
                title: title.into(),
                description: "What was asked.".into(),
                done,
            }),
            title: title.map(Into::into),
            subtitle: subtitle.map(Into::into),
            ..spawned()
        }
    }

    #[test]
    fn a_member_row_is_named_by_its_task_else_by_its_agent() {
        let yolo = "xYOLO label in bottom-left selector";
        let cases = [
            (
                "the task handed to it",
                titled(Some((yolo, false)), Some("Chat"), None),
                yolo,
            ),
            (
                "a finished task, unmarked",
                titled(Some(("Footer", true)), None, None),
                "Footer",
            ),
            (
                "its own title",
                titled(None, Some("Parser escapes"), Some("Sub")),
                "Parser escapes",
            ),
            (
                "its subtask",
                titled(None, None, Some("Write the tests")),
                "Write the tests",
            ),
            (
                "blanks, as while it starts",
                titled(Some((" ", false)), Some(" "), None),
                "rust-engineer",
            ),
            ("nothing: its agent", spawned(), "rust-engineer"),
        ];
        for (case, member, named) in cases {
            let shown = channel_member_row_name(&member);
            assert_eq!(shown, named, "{case}");
            assert!(!shown.contains("#770"), "{case}: never its number");
        }
    }

    #[test]
    fn an_untitled_member_of_no_definition_falls_back_on_its_name() {
        let subagent = AgentSummary {
            definition: None,
            depth: 1,
            ..spawned()
        };
        assert_eq!(channel_member_row_name(&subagent), "subagent");
        let coordinator = AgentSummary {
            definition: None,
            name: "Coordinator".into(),
            ..spawned()
        };
        assert_eq!(channel_member_row_name(&coordinator), "Coordinator");
    }

    #[test]
    fn a_programmed_row_keeps_its_name_over_its_title() {
        let runner = AgentSummary {
            id: "merge-runner:c1".into(),
            name: "merge-runner".into(),
            title: Some("Idle".into()),
            system: Some(ProgrammedAgent::MergeRunner),
            ..AgentSummary::default()
        };
        assert_eq!(channel_member_row_name(&runner), "merge-runner");
    }

    #[test]
    fn the_kind_of_agent_stays_its_definition_whatever_its_task() {
        let member = titled(Some(("Footer links", false)), None, None);
        assert_eq!(channel_member_label(&member), "rust-engineer");
    }
}
