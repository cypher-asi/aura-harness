//! The card of a channel's agents at work, open while the pointer is on
//! the count at the right end of its CHANNELS row
//! (`app::apps::channels::active`). It stands right of the count, its
//! top on the row, inside the screen, in a rounded `card_border` round
//! `card_fill`, under the menus and modals:
//!
//! ```text
//!  ⠹  zode     2 ╭──────────────────────────────╮
//!                │ RUS431 VM login token issue  │
//!                │ ⎇  cypher-asi/aura-harness   │
//!                │    aura/vm-login-rus431      │
//!                │ 🗀  ~/code/aura-harness       │
//!                │    Local                     │
//!                │                              │
//!                │ RUS429 Open chats by name    │
//!                │ …                            │
//!                ╰──────────────────────────────╯
//! ```
//!
//! Each entry is the agent's code (its name when it has none) in
//! `muted` and its task title, then its repo/branch and folder block
//! (`components::workspace_block_lines`). Entries the screen has no room
//! for give way to a muted `+N more`.

use super::text::display_width;
use crate::components::{truncate_line, workspace_block_lines};
use crate::design::{card_border, card_fill};
use crate::events::AgentSummary;
use crate::workspace::WorkspaceBlock;
use crate::{App, Theme};
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph},
    Frame,
};

/// Fewest columns the card takes, borders included.
const MIN_WIDTH: usize = 28;
/// Most columns the card takes, borders included.
const MAX_WIDTH: usize = 48;
/// Columns of the borders and the blank inside each.
const FRAME_COLUMNS: usize = 4;
/// Rows of the borders.
const FRAME_ROWS: usize = 2;

/// Draw the card of the channel whose count the pointer is on, when no
/// modal hides it.
pub(super) fn render(frame: &mut Frame, app: &App, theme: &Theme) {
    if app.modal().is_some() {
        return;
    }
    let (Some((index, channel)), Some(rows)) =
        (app.hovered_channel_active(), app.channel_rows_area())
    else {
        return;
    };
    let Some(offset) = index.checked_sub(app.channels_scroll()) else {
        return;
    };
    let members = app.channel_active_members(channel);
    let entries: Vec<Vec<Line<'static>>> = members
        .iter()
        .map(|member| entry(app, member, MAX_WIDTH - FRAME_COLUMNS, theme))
        .collect();
    let screen = frame.area();
    let width = card_width(&entries).min(usize::from(screen.width));
    let lines = fit(
        entries,
        usize::from(screen.height).saturating_sub(FRAME_ROWS),
        theme,
    );
    let height = u16::try_from(lines.len() + FRAME_ROWS).unwrap_or(u16::MAX);
    let row = rows
        .y
        .saturating_add(u16::try_from(offset).unwrap_or(u16::MAX));
    let anchor = (rows.x.saturating_add(rows.width).saturating_add(1), row);
    let area = place(screen, anchor, (u16::try_from(width).unwrap_or(0), height));
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(card_border(theme)))
        .style(Style::default().bg(card_fill(theme)))
        .padding(Padding::horizontal(1));
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// One agent's entry, `width` columns at most: its heading, then where
/// it works.
fn entry(app: &App, member: &AgentSummary, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let view = member.workspace.clone().unwrap_or_default();
    let home = dirs::home_dir();
    let block = WorkspaceBlock::new(&view, app.placement_of(&member.id), home.as_deref());
    let mut lines = vec![heading(member, width, theme)];
    lines.extend(workspace_block_lines(
        &block,
        width,
        app.host_icons(),
        theme,
    ));
    lines
}

/// `RUS431 VM login token issue`: the code, or the name without one, in
/// `muted`, then the task's title. With no title the code or name alone,
/// in `text`.
fn heading(member: &AgentSummary, width: usize, theme: &Theme) -> Line<'static> {
    let title = member
        .title
        .as_deref()
        .or(member.subtitle.as_deref())
        .filter(|title| !title.trim().is_empty());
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
fn card_width(entries: &[Vec<Line<'static>>]) -> usize {
    let widest = entries.iter().flatten().map(Line::width).max().unwrap_or(0);
    (widest + FRAME_COLUMNS).clamp(MIN_WIDTH, MAX_WIDTH)
}

/// The entries, a blank line between each, in `rows` at most: entries
/// that don't fit give way, whole, to a muted `+N more`.
fn fit(entries: Vec<Vec<Line<'static>>>, rows: usize, theme: &Theme) -> Vec<Line<'static>> {
    let total = entries.len();
    let mut lines: Vec<Line<'static>> = Vec::new();
    for (shown, entry) in entries.into_iter().enumerate() {
        let gap = usize::from(shown > 0);
        let rest = total - shown - 1;
        // Room for this entry, and for the `+N more` line if any follow.
        let need = lines.len() + gap + entry.len() + usize::from(rest > 0);
        if need > rows {
            let more = format!("+{} more", total - shown);
            lines.push(Line::from(Span::styled(
                more,
                Style::default().fg(theme.colors.muted),
            )));
            break;
        }
        if gap > 0 {
            lines.push(Line::default());
        }
        lines.extend(entry);
    }
    lines
}

/// The card's area: `size` at `anchor`, moved left and up as far as it
/// needs to stay on `screen`.
fn place(screen: Rect, (x, y): (u16, u16), (width, height): (u16, u16)) -> Rect {
    let width = width.min(screen.width);
    let height = height.min(screen.height);
    let right = screen.x + screen.width;
    let bottom = screen.y + screen.height;
    Rect::new(
        x.min(right - width).max(screen.x),
        y.min(bottom - height).max(screen.y),
        width,
        height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_moves_left_and_up_to_stay_on_screen() {
        let screen = Rect::new(0, 0, 100, 30);
        assert_eq!(place(screen, (40, 5), (30, 8)), Rect::new(40, 5, 30, 8));
        assert_eq!(place(screen, (90, 28), (30, 8)), Rect::new(70, 22, 30, 8));
        assert_eq!(place(screen, (0, 0), (120, 40)), Rect::new(0, 0, 100, 30));
    }

    #[test]
    fn entries_that_do_not_fit_give_way_to_a_count_of_them() {
        let theme = Theme::default();
        let entry = |n: usize| vec![Line::from(format!("e{n}")); 3];
        let text = |lines: &[Line<'_>]| {
            lines
                .iter()
                .map(|line| line.to_string())
                .collect::<Vec<_>>()
        };
        let all = fit((0..2).map(entry).collect(), 20, &theme);
        assert_eq!(text(&all), ["e0", "e0", "e0", "", "e1", "e1", "e1"]);
        let cut = fit((0..3).map(entry).collect(), 7, &theme);
        assert_eq!(text(&cut), ["e0", "e0", "e0", "+2 more"]);
    }
}
