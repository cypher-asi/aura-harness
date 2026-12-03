//! The ACTIVE and ARCHIVED sections of a channel's MEMBERS. ACTIVE is one
//! header row, ending in how many members it lists, and starts open.
//! ARCHIVED, once a member is archived, is its header on the next row,
//! ending in how many are archived, and starts folded. Opened, it lists the
//! archived members under a one-row heading for each day they were
//! archived on, the newest first (see `day_heading`), each archived
//! member two rows as a member does, in gray: the gray dot of an agent
//! row, the cloud when it had a cloud machine, the permanent agent it was
//! an instance of, with its code at the right in the members' code
//! column, then the task it did. A click on a header folds or opens its
//! section or day. A click on an archived member shows its chat, and it
//! stays archived.
//!
//! ```text
//!  ▾  ACTIVE                     1
//!  ●  rust-engineer             REN4
//!     Working…
//!  ▾  ARCHIVED                   1
//!  ▾  YESTERDAY
//!  ●  reviewer                  REV2
//!     Review the parser
//! ```

use super::channel_side::{member_code, member_name};
use super::day_heading::day_heading;
use super::text::display_width;
use crate::app::{DayList, HoverTarget};
use crate::components::{CellState, HeadingGap, ListHeading, StatusDot, StatusIcon};
use crate::events::{AgentSummary, ChannelSummary};
use crate::host::PlacementView;
use crate::view::{ItemCloud, ListItem, ListRow, RowEnd, SecondRow};
use crate::{App, Theme};

/// What an archived member's second row says when it has no title.
const DONE: &str = "Done";

/// How wide the code column at the right of MEMBERS is: the widest code
/// of `channel`'s members, those in ARCHIVED too, so the codes line up.
pub(super) fn code_width(app: &App, channel: &ChannelSummary) -> usize {
    (channel.members.iter())
        .chain(&channel.archived_members)
        .filter_map(|member| member_code(app, member))
        .map(display_width)
        .max()
        .unwrap_or(0)
}

/// MEMBERS row `index` when it is a section header, the heading of an
/// archived day or an archived member,
/// with codes in a column `code_width` wide. `None` for a member at work.
pub(super) fn row(
    app: &App,
    channel: &ChannelSummary,
    code_width: usize,
    index: usize,
    theme: &Theme,
) -> Option<ListRow> {
    if index == app.channel_active_header() {
        let shown = ("ACTIVE", channel.members.len(), app.channel_active_open());
        return Some(section(app, index, shown));
    }
    if let Some(day) = app.channel_archive_day_at(index) {
        let open = app.channel_day_open(DayList::Archived, day);
        let hovered = app.hover() == Some(HoverTarget::ChannelMemberRow(index));
        let heading = day_heading(day, open, false, hovered).with_gap(HeadingGap::None);
        return Some(ListRow::Heading(heading));
    }
    let header = app.channel_archive_header()?;
    if index == header {
        let archived = channel.archived_members.len();
        let shown = ("ARCHIVED", archived, app.channel_archive_open());
        return Some(section(app, index, shown));
    }
    let member = channel
        .archived_members
        .get(index.checked_sub(header + 1)?)?;
    Some(ListRow::Item(archived_item(
        app, member, code_width, index, theme,
    )))
}

/// A section header on one row: its chevron, its label and how many
/// members it holds, lit while the pointer is on it.
fn section(app: &App, index: usize, (label, count, open): (&str, usize, bool)) -> ListRow {
    let hovered = app.hover() == Some(HoverTarget::ChannelMemberRow(index));
    let heading = ListHeading::foldable(label, open).with_count(count);
    ListRow::Heading(heading.with_hover(hovered))
}

/// An archived member, in gray, with the dot of an agent row and the cloud
/// when it had a machine of its own. Lit while its chat is on screen.
fn archived_item(
    app: &App,
    member: &AgentSummary,
    code_width: usize,
    index: usize,
    theme: &Theme,
) -> ListItem {
    let selected = member.id == app.active_agent_id();
    let hovered = app.hover() == Some(HoverTarget::ChannelMemberRow(index));
    let state = CellState::of(selected, hovered);
    let muted = theme.colors.muted;
    ListItem {
        guides: Some(String::new()),
        guides_color: Some(muted),
        name_color: Some(muted),
        end: Some(RowEnd::Code {
            code: member_code(app, member).map(str::to_owned),
            column: code_width,
        }),
        cloud: member.cloud_machine.then(|| ItemCloud {
            text: PlacementView::Cloud.mark(app.host_icons()),
            color: muted,
        }),
        second: Some(SecondRow {
            guides: String::new(),
            text: task_of(member).to_owned(),
            color: muted,
        }),
        ..ListItem::new(
            state,
            StatusIcon::new(StatusDot::Waiting.glyph(), muted),
            member_name(member),
        )
    }
}

/// What an archived member did: its title, else [`DONE`].
fn task_of(member: &AgentSummary) -> &str {
    member
        .title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .unwrap_or(DONE)
}
