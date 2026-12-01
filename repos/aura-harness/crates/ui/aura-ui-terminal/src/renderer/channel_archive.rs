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
use crate::app::{AgentRowEnd, HoverTarget, PanelFocus, CHANNEL_MEMBER_ROWS};
use crate::components::{
    cell_style, content_text, detail_row, tree_row, CellState, StatusIcon, ROW_INSET,
};
use crate::events::{AgentSummary, ChannelSummary};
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

/// The two rows of MEMBERS row `index` when it is in ARCHIVE, `width`
/// columns wide, with codes in a column `code_width` wide: the header
/// under a blank row, or an archived member. `None` above ARCHIVE.
pub(super) fn rows<'a>(
    app: &App,
    channel: &ChannelSummary,
    (width, code_width): (usize, usize),
    index: usize,
    theme: &Theme,
) -> Option<[Line<'a>; CHANNEL_MEMBER_ROWS]> {
    let header = app.channel_archive_header()?;
    if index == header {
        let title = format!("{:ROW_INSET$}ARCHIVE", "");
        return Some([
            Line::default(),
            Line::from(Span::styled(title, content_text(theme))),
        ]);
    }
    let member = channel
        .archived_members
        .get(index.checked_sub(header + 1)?)?;
    // Lit by the keyboard while the panel is focused, else while its
    // chat is on screen.
    let selected = if app.focus() == PanelFocus::Sandbox {
        app.selected_channel_member() == index
    } else {
        member.id == app.active_agent_id()
    };
    let hovered = app.hover() == Some(HoverTarget::ChannelMemberRow(index));
    let state = CellState::of(selected, hovered);
    let gray = Style::default().fg(theme.colors.muted);
    let end = AgentRowEnd::definition(width, (member_code(app, member), code_width));
    let name = tree_row(
        width,
        ("", theme.colors.muted),
        StatusIcon::new("", theme.colors.muted),
        (member_name(member), None),
        cell_style(theme, state, gray),
        (&end, None),
        &[],
    );
    let task = cell_style(theme, state, gray);
    let task = detail_row(width, "", task_of(member), (task.bg, task.text), theme);
    Some([name, task])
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
