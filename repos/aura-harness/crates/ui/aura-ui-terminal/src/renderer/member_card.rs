//! The card of a channel member, open while the pointer is on its code in
//! MEMBERS (`app::apps::channels::member_card`). It stands left of the
//! panel, its right edge a column short of the rows and its top on the
//! member's row, inside the screen, in the hover card frame
//! (`hover_card`), under the menus and modals:
//!
//! ```text
//! ╭──────────────────────────────────────────────╮
//! │ RUS433 rust-engineer                         │ ●  rust-engineer  RUS433
//! │                                              │    Member hover card
//! │ Member hover card                            │
//! │ Hovering a member's name in the Members      │
//! │ panel shows a card…                          │
//! │                                              │
//! │ Todos · 1 of 3 done                          │
//! │ ✓ Read the channel card                      │
//! │ ◐ Draw the member card                       │
//! │ ☐ Ship it                                    │
//! │                                              │
//! │ 2 messages queued                            │
//! ╰──────────────────────────────────────────────╯
//! ```
//!
//! The model is `aura_ui::member_card::MemberCard`: the todos and queue
//! come from the HUD the UI keeps for each agent (`App::hud_of`), the
//! task from the member's row. With none of them the card says so:
//! `No task`, `No todos`, `Nothing queued`.

use super::hover_card::{self, place, FRAME_COLUMNS, FRAME_ROWS, MAX_WIDTH, MIN_WIDTH};
use super::plans::{marker, marker_color, todo_style};
use crate::app::MemberCardSpot;
use crate::components::{truncate_line, wrap_title};
use crate::events::TodoState;
use crate::member_card::{MemberCard, MemberTaskView, DONE_MARK, NO_TASK};
use crate::{App, Theme};
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    Frame,
};

/// Most rows a task's description takes; the last ends in `…` when cut.
const DESCRIPTION_ROWS: usize = 4;

/// Draw the card of the member whose code the pointer is on, when no
/// modal hides it. Returns where it was drawn.
pub(super) fn render(frame: &mut Frame, app: &App, theme: &Theme) -> Option<Rect> {
    if app.modal().is_some() {
        return None;
    }
    let spot = app.hovered_channel_member_card()?;
    let hud = app.hud_of(&spot.member.id);
    let todos = hud.map_or(&[][..], |hud| hud.todos.as_slice());
    let queued = hud.map_or(0, |hud| hud.queue.len());
    let card = MemberCard::new(spot.member, todos, queued);
    let screen = frame.area();
    let width = card_width(screen, spot.rows);
    let mut lines = card_lines(&card, width - FRAME_COLUMNS, theme);
    lines.truncate(usize::from(screen.height).saturating_sub(FRAME_ROWS));
    let size = (
        u16::try_from(width).unwrap_or(u16::MAX),
        hover_card::height_of(lines.len()),
    );
    let area = area_of(screen, &spot, size);
    hover_card::draw(frame, area, lines, app, theme);
    Some(area)
}

/// The card's columns, borders included: [`MAX_WIDTH`], or the room left
/// of the panel when that is less, never under [`MIN_WIDTH`] unless the
/// screen is narrower still.
fn card_width(screen: Rect, rows: Rect) -> usize {
    let room = usize::from(rows.x.saturating_sub(screen.x + 1));
    MAX_WIDTH
        .min(room)
        .max(MIN_WIDTH)
        .min(usize::from(screen.width))
        .max(FRAME_COLUMNS + 1)
}

/// Where a card of `size` goes for `spot`: its right edge a column left
/// of the rows, its top on the member's row, kept on `screen`.
fn area_of(screen: Rect, spot: &MemberCardSpot<'_>, size: (u16, u16)) -> Rect {
    let x = spot.rows.x.saturating_sub(size.0.saturating_add(1));
    place(screen, (x, spot.row), size)
}

/// Every line of `card`, `width` columns at most: who, the task, the
/// todos and the queue, a blank line between each.
pub(super) fn card_lines(card: &MemberCard, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = vec![heading(card, width, theme), Line::default()];
    lines.extend(task_lines(card, width, theme));
    lines.push(Line::default());
    lines.extend(todo_lines(card, width, theme));
    lines.push(Line::default());
    let queued = Style::default().fg(if card.queued > 0 {
        theme.colors.text
    } else {
        theme.colors.muted
    });
    lines.push(Line::from(Span::styled(card.queued_text(), queued)));
    lines
}

/// `RUS433 rust-engineer`: the code in `muted`, then the permanent agent
/// or name in `text`.
fn heading(card: &MemberCard, width: usize, theme: &Theme) -> Line<'static> {
    let text = Style::default().fg(theme.colors.text);
    let Some(code) = card.code.as_deref() else {
        return Line::from(Span::styled(truncate_line(&card.who, width), text));
    };
    let code = truncate_line(code, width);
    let room = width.saturating_sub(super::display_width(&code) + 1);
    Line::from(vec![
        Span::styled(code, Style::default().fg(theme.colors.muted)),
        Span::raw(" "),
        Span::styled(truncate_line(&card.who, room), text),
    ])
}

/// The task's title in bold `text` (after a green `✓` once done), then
/// what it asked in `muted`, at most [`DESCRIPTION_ROWS`] rows; else
/// [`NO_TASK`] in `muted`.
fn task_lines(card: &MemberCard, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let muted = Style::default().fg(theme.colors.muted);
    let Some(task) = card.task.as_ref() else {
        return vec![Line::from(Span::styled(NO_TASK, muted))];
    };
    let mut lines = Vec::new();
    if !task.title.trim().is_empty() {
        lines.push(title_line(task, width, theme));
    }
    if !task.description.trim().is_empty() {
        let rows = wrap_title(task.description.trim(), width, DESCRIPTION_ROWS);
        lines.extend(
            rows.into_iter()
                .map(|row| Line::from(Span::styled(row, muted))),
        );
    }
    lines
}

/// The task's title in bold `text`, `width` columns at most; a finished
/// one starts with [`DONE_MARK`] in a completed todo's color, as its row
/// starts with it.
fn title_line(task: &MemberTaskView, width: usize, theme: &Theme) -> Line<'static> {
    let bold = Style::default()
        .fg(theme.colors.text)
        .add_modifier(Modifier::BOLD);
    let title = task.title.trim();
    if !task.done {
        return Line::from(Span::styled(truncate_line(title, width), bold));
    }
    let room = width.saturating_sub(super::display_width(DONE_MARK) + 1);
    let mark = Style::default().fg(marker_color(TodoState::Completed, theme));
    Line::from(vec![
        Span::styled(DONE_MARK, mark),
        Span::raw(" "),
        Span::styled(truncate_line(title, room), bold),
    ])
}

/// `Todos · 1 of 3 done` in `muted`, then each todo's marker in its
/// state's color and its text, then `+N more` for those left out; else
/// `No todos` alone.
fn todo_lines(card: &MemberCard, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let muted = Style::default().fg(theme.colors.muted);
    let mut lines = vec![Line::from(Span::styled(card.todos_heading(), muted))];
    for todo in &card.todos {
        let mark = marker(todo.state);
        let room = width.saturating_sub(super::display_width(mark) + 1);
        lines.push(Line::from(vec![
            Span::styled(mark, Style::default().fg(marker_color(todo.state, theme))),
            Span::raw(" "),
            Span::styled(
                truncate_line(&todo.content, room),
                todo_style(todo.state, theme),
            ),
        ]));
    }
    if card.hidden_todos > 0 {
        let more = format!("+{} more", card.hidden_todos);
        lines.push(Line::from(Span::styled(more, muted)));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_stands_left_of_the_rows_and_stays_on_screen() {
        let screen = Rect::new(0, 0, 120, 30);
        let rows = Rect::new(90, 4, 28, 20);
        let member = crate::events::AgentSummary::default();
        let spot = |row| MemberCardSpot {
            member: &member,
            row,
            rows,
        };
        let width = card_width(screen, rows);
        assert_eq!(width, MAX_WIDTH);
        let area = area_of(screen, &spot(6), (48, 10));
        assert_eq!((area.x + area.width, area.y), (89, 6));
        let low = area_of(screen, &spot(26), (48, 10));
        assert_eq!(low.y + low.height, 30, "moved up to stay on screen");

        let narrow = Rect::new(0, 0, 50, 30);
        let near = Rect::new(20, 4, 28, 20);
        assert_eq!(card_width(narrow, near), MIN_WIDTH, "never under the least");
        let tiny = Rect::new(0, 0, 10, 5);
        assert_eq!(card_width(tiny, near), 10, "the screen's width at most");
    }
}
