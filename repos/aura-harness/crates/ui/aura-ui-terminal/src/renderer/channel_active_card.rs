//! The card of a channel's agents at work, open while the pointer is on
//! the count at the right end of its CHANNELS row
//! (`app::apps::channels::active`). It stands right of the count, its
//! top on the row, inside the screen, in the popup frame (`hover_card`),
//! under the menus and modals.
//!
//! The agents are grouped by where they work, branch aside
//! (`aura_ui::workspace_group`): the repo, the folder and whether they run
//! here or in the cloud. Each group shows that place once, the repo row
//! with no branch and the folder over `Local` or `Cloud`, then how many
//! agents work there, a blank line, and each agent: its code (its name
//! when it has none) in `muted` and its task title, then its own branch.
//! Agents in one place, the usual case, make one group; several places
//! make one group each, a blank line between them.
//!
//! ```text
//!  ⠹  zode     2 ╭──────────────────────────────╮
//!                │ ⎇  cypher-asi/aura-harness   │
//!                │ 🗀  ~/code/aura-harness       │
//!                │    Cloud                     │
//!                │ 2 agents                     │
//!                │                              │
//!                │ RUS431 VM login token issue  │
//!                │ ⎇  aura/vm-login-rus431      │
//!                │ RUS429 Open chats by name    │
//!                │ ⎇  aura/open-chats-rus429    │
//!                ╰──────────────────────────────╯
//! ```
//!
//! Agents the screen has no room for give way, whole, to a muted
//! `+N more`; a group's head is drawn only with its first agent under it.

use super::hover_card::{self, place, FRAME_COLUMNS, FRAME_ROWS, MAX_WIDTH, MIN_WIDTH};
use super::text::display_width;
use crate::components::{truncate_line, workspace_block_lines, WORKSPACE_TEXT_COLUMN};
use crate::design::icon_color;
use crate::events::AgentSummary;
use crate::icon::Icon;
use crate::member_card::shown_title;
use crate::workspace::WorkspaceView;
use crate::workspace_group::{agents_label, branch_of, group_by_place, WorkspacePlace};
use crate::{App, Theme};
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    Frame,
};
use std::path::Path;

/// The agents of one place, in list order.
type Group<'a> = (WorkspacePlace, Vec<&'a AgentSummary>);

/// A run of the card's lines that shows or gives way whole.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    /// A group's place and how many agents work there
    Head(Vec<Line<'static>>),
    /// One agent: its heading and its branch
    Agent(Vec<Line<'static>>),
}

impl Piece {
    fn lines(&self) -> &[Line<'static>] {
        match self {
            Self::Head(lines) | Self::Agent(lines) => lines,
        }
    }
}

/// How the card's lines are drawn.
#[derive(Debug, Clone, Copy)]
struct CardLook<'a> {
    /// Columns inside the frame
    width: usize,
    /// Whether the icons are the hosted characters
    icons: bool,
    /// The home folder, shown as `~`
    home: Option<&'a Path>,
}

/// Draw the card of the channel whose count the pointer is on, when no
/// modal hides it. Returns where it was drawn.
pub(super) fn render(frame: &mut Frame, app: &App, theme: &Theme) -> Option<Rect> {
    if app.modal().is_some() {
        return None;
    }
    let (Some((index, channel)), Some(rows)) =
        (app.hovered_channel_active(), app.channel_rows_area())
    else {
        return None;
    };
    let offset = index.checked_sub(app.channels_scroll())?;
    let members = app.channel_active_members(channel);
    let groups = group_by_place(members.into_iter().map(|member| {
        let view = member.workspace.clone().unwrap_or_default();
        (
            WorkspacePlace::of(&view, app.placement_of(&member.id)),
            member,
        )
    }));
    let home = dirs::home_dir();
    let look = CardLook {
        width: MAX_WIDTH - FRAME_COLUMNS,
        icons: app.host_icons(),
        home: home.as_deref(),
    };
    let pieces = card_pieces(&groups, look, theme);
    let screen = frame.area();
    let width = card_width(&pieces).min(usize::from(screen.width));
    let lines = fit(
        pieces,
        usize::from(screen.height).saturating_sub(FRAME_ROWS),
        theme,
    );
    let height = hover_card::height_of(lines.len());
    let row = rows
        .y
        .saturating_add(u16::try_from(offset).unwrap_or(u16::MAX));
    let anchor = (rows.x.saturating_add(rows.width).saturating_add(1), row);
    let area = place(screen, anchor, (u16::try_from(width).unwrap_or(0), height));
    hover_card::draw(frame, area, lines, app, theme);
    Some(area)
}

/// Each group's head, then each of its agents.
fn card_pieces(groups: &[Group<'_>], look: CardLook<'_>, theme: &Theme) -> Vec<Piece> {
    let mut pieces = Vec::new();
    for (place, members) in groups {
        pieces.push(Piece::Head(head(place, members.len(), look, theme)));
        pieces.extend(
            members
                .iter()
                .map(|member| Piece::Agent(agent(member, look, theme))),
        );
    }
    pieces
}

/// A group's place, its repo and folder rows, then `N agents` in `muted`.
fn head(
    place: &WorkspacePlace,
    count: usize,
    look: CardLook<'_>,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = workspace_block_lines(&place.block(look.home), look.width, look.icons, theme);
    lines.push(Line::from(Span::styled(
        truncate_line(&agents_label(count), look.width),
        Style::default().fg(theme.colors.muted),
    )));
    lines
}

/// One agent: its heading, then its branch when it has one.
fn agent(member: &AgentSummary, look: CardLook<'_>, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = vec![heading(member, look.width, theme)];
    let view = member
        .workspace
        .as_ref()
        .map_or_else(WorkspaceView::default, Clone::clone);
    if let Some(branch) = branch_of(&view) {
        lines.push(branch_line(branch, look, theme));
    }
    lines
}

/// `⎇  aura/fix-login-rus431`: the branch icon in the icon column, the
/// branch in `muted` from the text column, as the workspace rows read.
fn branch_line(branch: &str, look: CardLook<'_>, theme: &Theme) -> Line<'static> {
    let glyph = Icon::Branch.glyph(look.icons);
    let pad = WORKSPACE_TEXT_COLUMN.saturating_sub(display_width(glyph));
    let room = look.width.saturating_sub(WORKSPACE_TEXT_COLUMN);
    Line::from(vec![
        Span::styled(glyph.to_owned(), Style::default().fg(icon_color(theme))),
        Span::raw(" ".repeat(pad)),
        Span::styled(
            truncate_line(branch, room),
            Style::default().fg(theme.colors.muted),
        ),
    ])
}

/// `RUS431 VM login token issue`: the code, or the name without one, in
/// `muted`, then the task's title as the member's row shows it
/// (`member_card::shown_title`). With no title the code or name alone,
/// in `text`.
fn heading(member: &AgentSummary, width: usize, theme: &Theme) -> Line<'static> {
    let title = shown_title(member).map(|(title, _)| title);
    let who = member.code.as_deref().unwrap_or(&member.name);
    let text = Style::default().fg(theme.colors.text);
    let Some(title) = title else {
        return Line::from(Span::styled(truncate_line(who, width), text));
    };
    let who = truncate_line(who, width);
    let room = width.saturating_sub(display_width(&who) + 1);
    Line::from(vec![
        Span::styled(who, Style::default().fg(theme.colors.muted)),
        Span::raw(" "),
        Span::styled(truncate_line(title, room), text),
    ])
}

/// The card's columns, borders included: its widest line's, between
/// [`MIN_WIDTH`] and [`MAX_WIDTH`].
fn card_width(pieces: &[Piece]) -> usize {
    let widest = pieces
        .iter()
        .flat_map(Piece::lines)
        .map(Line::width)
        .max()
        .unwrap_or(0);
    (widest + FRAME_COLUMNS).clamp(MIN_WIDTH, MAX_WIDTH)
}

/// The pieces in `rows` at most: a blank line before every head but the
/// first and between a head and its first agent, none between agents.
/// Agents that don't fit give way, whole, to a muted `+N more`, and a
/// head shows only with its first agent.
fn fit(pieces: Vec<Piece>, rows: usize, theme: &Theme) -> Vec<Line<'static>> {
    let total = pieces
        .iter()
        .filter(|piece| matches!(piece, Piece::Agent(_)))
        .count();
    let mut shown = 0;
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut waiting: Option<Vec<Line<'static>>> = None;
    for piece in pieces {
        let agent = match piece {
            Piece::Head(head) => {
                waiting = Some(head);
                continue;
            }
            Piece::Agent(agent) => agent,
        };
        // A head going first takes its rows, the gap before it (but for
        // the card's first) and the gap after it.
        let head_rows = waiting
            .as_ref()
            .map_or(0, |head| usize::from(!lines.is_empty()) + head.len() + 1);
        let rest = total - shown - 1;
        let need = lines.len() + head_rows + agent.len() + usize::from(rest > 0);
        if need > rows {
            let more = format!("+{} more", total - shown);
            lines.push(Line::from(Span::styled(
                more,
                Style::default().fg(theme.colors.muted),
            )));
            break;
        }
        if let Some(head) = waiting.take() {
            if !lines.is_empty() {
                lines.push(Line::default());
            }
            lines.extend(head);
            lines.push(Line::default());
        }
        lines.extend(agent);
        shown += 1;
    }
    lines
}

#[cfg(test)]
mod tests;
