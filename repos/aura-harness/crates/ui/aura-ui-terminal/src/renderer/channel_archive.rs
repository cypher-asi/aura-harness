//! The ARCHIVE section at the bottom of a channel's MEMBERS: below a blank
//! row, its header, then each member archived once its task was done, the
//! newest last. Each takes two rows as a member does, in gray: the
//! permanent agent it was an instance of, with its code at the right in
//! the members' code column, then the task it did. A click or Enter on
//! one shows its chat, and it stays archived.
//!
//! ```text
//!  @  rust-engineer             REN4
//!     Working…
//!
//!  ARCHIVE
//!     rust-engineer             REN3
//!     Fix parser escapes
//! ```

use super::channel_side::{member_code, member_name};
use super::text::display_width;
use crate::app::HoverTarget;
use crate::components::{CellState, StatusIcon};
use crate::events::{AgentSummary, ChannelSummary};
use crate::view::{ListItem, ListRow, RowEnd, SecondRow};
use crate::{App, Theme};

/// What an archived member's second row says when it has no title.
const DONE: &str = "Done";

/// How wide the code column at the right of MEMBERS is: the widest code
/// of `channel`'s members, those in ARCHIVE too, so the codes line up.
pub(super) fn code_width(app: &App, channel: &ChannelSummary) -> usize {
    (channel.members.iter())
        .chain(&channel.archived_members)
        .filter_map(|member| member_code(app, member))
        .map(display_width)
        .max()
        .unwrap_or(0)
}

/// MEMBERS row `index` when it is in ARCHIVE, with codes in a column
/// `code_width` wide: the header under a blank row, or an archived
/// member. `None` above ARCHIVE.
pub(super) fn row(
    app: &App,
    channel: &ChannelSummary,
    code_width: usize,
    index: usize,
    theme: &Theme,
) -> Option<ListRow> {
    let header = app.channel_archive_header()?;
    if index == header {
        return Some(ListRow::Section("ARCHIVE".to_owned()));
    }
    let member = channel
        .archived_members
        .get(index.checked_sub(header + 1)?)?;
    // Lit while its chat is on screen.
    let selected = member.id == app.active_agent_id();
    let hovered = app.hover() == Some(HoverTarget::ChannelMemberRow(index));
    let state = CellState::of(selected, hovered);
    Some(ListRow::Item(ListItem {
        guides: Some(String::new()),
        guides_color: Some(theme.colors.muted),
        end: Some(RowEnd::Code {
            code: member_code(app, member).map(str::to_owned),
            column: code_width,
        }),
        second: Some(SecondRow {
            guides: String::new(),
            text: task_of(member).to_owned(),
            color: theme.colors.muted,
        }),
        ..ListItem::new(
            state,
            StatusIcon::new("", theme.colors.muted),
            member_name(member),
        )
    }))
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
