//! The ACTIVE and ARCHIVED sections of a channel's MEMBERS. ACTIVE is one
//! header row and a blank row under it, and starts open. ARCHIVED, once a
//! member is archived, is a blank row then its header, and starts folded;
//! opened, each archived member takes two rows as a member does, in gray:
//! the `@` of a member, the cloud when it had a cloud machine, the
//! permanent agent it was an instance of, with its code at the right in
//! the members' code column, then the task it did. A click on a header
//! folds or opens its section. A click on an archived member shows its
//! chat, and it stays archived.
//!
//! ```text
//!  ▾  ACTIVE
//!
//!  @  rust-engineer             REN4
//!     Working…
//!
//!  ▸  ARCHIVED
//! ```

use super::channel_side::{member_code, member_name};
use super::text::display_width;
use crate::animation::AURA_WIDTH;
use crate::app::{AgentRowEnd, HoverTarget, CHANNEL_MEMBER_ROWS};
use crate::components::{
    cell_style, content_text, detail_row, tree_row, CellState, RowCloud, StatusIcon, ROW_INSET,
};
use crate::events::{AgentSummary, ChannelSummary};
use crate::host::PlacementView;
use crate::{App, Theme};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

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

/// The two rows of the ACTIVE header: its chevron and name, then a blank.
pub(super) fn active_rows<'a>(app: &App, theme: &Theme) -> [Line<'a>; CHANNEL_MEMBER_ROWS] {
    let open = app.channel_active_open();
    let title = section_line(app, app.channel_active_header(), "ACTIVE", open, theme);
    [title, Line::default()]
}

/// The two rows of MEMBERS row `index` when it is in ARCHIVED, `width`
/// columns wide, with codes in a column `code_width` wide: the header
/// under a blank row, or an archived member. `None` above ARCHIVED.
pub(super) fn rows<'a>(
    app: &App,
    channel: &ChannelSummary,
    (width, code_width): (usize, usize),
    index: usize,
    theme: &Theme,
) -> Option<[Line<'a>; CHANNEL_MEMBER_ROWS]> {
    let header = app.channel_archive_header()?;
    if index == header {
        let open = app.channel_archive_open();
        let title = section_line(app, index, "ARCHIVED", open, theme);
        return Some([Line::default(), title]);
    }
    let member = channel
        .archived_members
        .get(index.checked_sub(header + 1)?)?;
    // Lit while its chat is on screen.
    let selected = member.id == app.active_agent_id();
    let hovered = app.hover() == Some(HoverTarget::ChannelMemberRow(index));
    let state = CellState::of(selected, hovered);
    let gray = Style::default().fg(theme.colors.muted);
    let cloud = member
        .cloud_machine
        .then(|| PlacementView::Cloud.mark().to_string());
    let mark = cloud.as_deref().map(|text| RowCloud {
        text,
        color: theme.colors.muted,
    });
    let end = AgentRowEnd::definition(width, (member_code(app, member), code_width))
        .with_cloud(mark.is_some());
    let name = tree_row(
        width,
        ("", theme.colors.muted),
        StatusIcon::new("@", theme.colors.muted),
        (member_name(member), None),
        cell_style(theme, state, gray),
        (&end, mark),
        &[],
    );
    let task = cell_style(theme, state, gray);
    let task = detail_row(width, "", task_of(member), (task.bg, task.text), theme);
    Some([name, task])
}

/// A section header: its chevron in the icon column, then `label`, lit
/// while the pointer is on it.
fn section_line<'a>(app: &App, index: usize, label: &str, open: bool, theme: &Theme) -> Line<'a> {
    let chevron = if open { "▾" } else { "▸" };
    let title = format!("{:ROW_INSET$}{chevron:<AURA_WIDTH$} {label}", "");
    let hovered = app.hover() == Some(HoverTarget::ChannelMemberRow(index));
    let cell = cell_style(theme, CellState::of(false, hovered), content_text(theme));
    let style = match cell.bg {
        Some(bg) => cell.text.bg(bg),
        None => cell.text,
    };
    Line::from(Span::styled(title, style))
}

/// Append a section's rows that still fit, and the row the next one starts on.
pub(super) fn push_section<'a>(
    lines: &mut Vec<Line<'a>>,
    rows: [Line<'a>; CHANNEL_MEMBER_ROWS],
    visible: usize,
    y: u16,
) -> u16 {
    let room = visible.saturating_sub(lines.len());
    let mut taken = 0;
    for row in rows.into_iter().take(room) {
        lines.push(row);
        taken += 1;
    }
    y.saturating_add(taken)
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
