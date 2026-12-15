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
//! │                                              │
//! │ Model    claude-opus-4-1                     │
//! │ Tokens   12.4k in · 3.1k out                 │
//! │ Cache    1.2M read · 84.0k write             │
//! │ Cost     $1.24                               │
//! │ Session  1h 12m                              │
//! │ Machine  €0.4210 · €0.0510/h                 │
//! │ Repo     cypher-asi/aura-harness             │
//! │ Branch   aura/member-card                    │
//! ╰──────────────────────────────────────────────╯
//! ```
//!
//! The model is `aura_ui::member_card::MemberCard`: the todos, queue and
//! usage come from the HUD the UI keeps for each agent (`App::hud_of`),
//! the usage once the member made a model call; the task, repo and branch
//! from the member's row; its machine's cost from its placement
//! (`App::placement_state_of`), when it is the agent placed on one. With none of them the card says so: `No task`,
//! `No todos`, `Nothing queued`, `No model calls yet`, `No repo or
//! branch`. The session's time is counted to the clock of the frame.
//!
//! The task's title is shown whole, wrapped onto as many rows as it
//! takes; the card grows to fit. Its prose (the title in bold, the
//! description and each todo's text) is on the content face, which a
//! front end that sets text in a proportional face draws there; its data
//! (the code and kind, `Todos · 1 of 3 done`, the markers, the queue
//! line, the placeholders and the facts) stays on the terminal face, so
//! its columns line up.
//!
//! A click on the member's name opens this card as a dialog over the chat
//! (`modals::member_card`), built by the same [`card_of`] and
//! [`card_lines`], so the two cannot drift apart.

use super::hover_card::{self, FRAME_COLUMNS, FRAME_ROWS};
use super::plans::{marker, marker_color, todo_style};
use crate::app::hud::SessionStats;
use crate::app::MemberCardSpot;
use crate::components::{chat_content, list_secondary, truncate_line, wrap_title};
use crate::events::{AgentSummary, TodoState};
use crate::member_card::{
    MemberCard, MemberFact, MemberTaskView, MemberUsage, DONE_MARK, FACT_LABEL_COLUMNS, NO_TASK,
};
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
    if let Some(crate::app::HoverTarget::ChannelMemberChip(index)) = app.hover() {
        let spot = app.member_card_spot(index)?;
        return super::member_tooltip::render(frame, app, spot, theme);
    }
    let spot = app.hovered_channel_member_card()?;
    let card = card_of(app, spot.member);
    let screen = frame.area();
    let width = card_width(screen, spot.rows);
    let now_ms = aura_core_types::time::now_ms();
    let mut lines = card_lines(&card, (width - FRAME_COLUMNS, now_ms), theme);
    lines.truncate(usize::from(screen.height).saturating_sub(FRAME_ROWS));
    let size = (
        u16::try_from(width).unwrap_or(u16::MAX),
        hover_card::height_of(lines.len()),
    );
    let area = area_of(screen, &spot, size);
    hover_card::draw(frame, area, lines, app, theme);
    Some(area)
}

/// The card of `member`: its todos, queue and usage from the HUD the UI
/// keeps for it (`App::hud_of`), its machine's cost from its placement
/// (`App::placement_state_of`), the rest from its row. The hover card
/// and the member card dialog (`modals::member_card`) both draw this, so
/// the two say the same.
pub(super) fn card_of(app: &App, member: &AgentSummary) -> MemberCard {
    let hud = app.hud_of(&member.id);
    let todos = hud.map_or(&[][..], |hud| hud.todos.as_slice());
    let queued = hud.map_or(0, |hud| hud.queue.len());
    let usage = hud.and_then(|hud| usage_of(&hud.stats));
    let placed = app.placement_state_of(&member.id);
    let machine = placed.and_then(|state| state.machine_cost.clone());
    let asleep = placed.is_some_and(|state| state.asleep);
    MemberCard::new(member, todos, queued)
        .with_usage(usage)
        .with_machine(machine, asleep)
}

/// The card's columns, borders included: [`MAX_WIDTH`], or the room left
/// of the panel when that is less, never under [`MIN_WIDTH`] unless the
/// screen is narrower still.
fn card_width(screen: Rect, rows: Rect) -> usize {
    hover_card::width_left_of(screen, rows)
}

/// Where a card of `size` goes for `spot`: its right edge a column left
/// of the rows, its top on the member's row, kept on `screen`.
fn area_of(screen: Rect, spot: &MemberCardSpot<'_>, size: (u16, u16)) -> Rect {
    hover_card::left_of(screen, (spot.row, spot.rows), size)
}

/// What the member's session used as its HUD keeps it, once it made a
/// model call.
fn usage_of(stats: &SessionStats) -> Option<MemberUsage> {
    (stats.calls > 0).then(|| MemberUsage {
        models: stats.models.clone(),
        input_tokens: stats.input_tokens,
        output_tokens: stats.output_tokens,
        cache_read_tokens: stats.cache_read_tokens,
        cache_write_tokens: stats.cache_write_tokens,
        cost: stats.cost_label(),
        started_ms: stats.started_ms,
    })
}

/// Every line of `card`, `width` columns at most: who, the task, the
/// todos, the queue and the facts as of `now_ms`, a blank line between
/// each.
pub(super) fn card_lines(
    card: &MemberCard,
    (width, now_ms): (usize, u64),
    theme: &Theme,
) -> Vec<Line<'static>> {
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
    lines.push(Line::default());
    lines.extend(
        card.facts(now_ms)
            .iter()
            .map(|fact| fact_line(fact, width, theme)),
    );
    lines
}

/// `Tokens   12.4k in · 3.1k out`: the label in `muted` padded to
/// [`FACT_LABEL_COLUMNS`], the value in `text`, or `muted` for a
/// placeholder; a placeholder without a label stands alone.
fn fact_line(fact: &MemberFact, width: usize, theme: &Theme) -> Line<'static> {
    let muted = Style::default().fg(theme.colors.muted);
    let value = if fact.muted {
        muted
    } else {
        Style::default().fg(theme.colors.text)
    };
    let Some(label) = fact.label else {
        return Line::from(Span::styled(truncate_line(&fact.value, width), value));
    };
    let label = truncate_line(label, width);
    let gap = FACT_LABEL_COLUMNS.saturating_sub(super::display_width(&label));
    let room = width.saturating_sub(FACT_LABEL_COLUMNS);
    Line::from(vec![
        Span::styled(label, muted),
        Span::raw(" ".repeat(gap)),
        Span::styled(truncate_line(&fact.value, room), value),
    ])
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

/// The task's title in full, bold, in the content face (after a green
/// `✓` once done), then what it asked in the content face's second tier,
/// at most [`DESCRIPTION_ROWS`] rows; else [`NO_TASK`] in `muted`, on
/// the terminal face as the card's other placeholders are.
fn task_lines(card: &MemberCard, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let Some(task) = card.task.as_ref() else {
        let muted = Style::default().fg(theme.colors.muted);
        return vec![Line::from(Span::styled(NO_TASK, muted))];
    };
    let mut lines = Vec::new();
    if !task.title.trim().is_empty() {
        lines.extend(title_lines(task, width, theme));
    }
    if !task.description.trim().is_empty() {
        let rows = wrap_title(task.description.trim(), width, DESCRIPTION_ROWS);
        let prose = list_secondary(theme);
        lines.extend(
            rows.into_iter()
                .map(|row| Line::from(Span::styled(row, prose))),
        );
    }
    lines
}

/// The task's whole title in bold `text` on the content face, wrapped at
/// word boundaries to `width` columns on as many rows as it takes, never
/// cut. A finished one starts with [`DONE_MARK`] in a completed todo's
/// color, as its row starts with it, and its later rows hang under the
/// title's first word.
fn title_lines(task: &MemberTaskView, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let bold = chat_content(theme).add_modifier(Modifier::BOLD);
    let title = task.title.trim();
    if !task.done {
        return wrap_title(title, width, usize::MAX)
            .into_iter()
            .map(|row| Line::from(Span::styled(row, bold)))
            .collect();
    }
    let indent = super::display_width(DONE_MARK) + 1;
    let mark = Style::default().fg(marker_color(TodoState::Completed, theme));
    wrap_title(title, width.saturating_sub(indent), usize::MAX)
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let lead = if index == 0 {
                vec![Span::styled(DONE_MARK, mark), Span::raw(" ")]
            } else {
                vec![Span::raw(" ".repeat(indent))]
            };
            Line::from([lead, vec![Span::styled(row, bold)]].concat())
        })
        .collect()
}

/// `Todos · 1 of 3 done` in `muted`, then each todo's marker in its
/// state's color and its text on the content face, then `+N more` for
/// those left out; else `No todos` alone. The heading, markers and count
/// stay on the terminal face.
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
                chat_content(theme).patch(todo_style(todo.state, theme)),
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
    use super::hover_card::{MAX_WIDTH, MIN_WIDTH};
    use super::*;

    #[test]
    fn a_fact_s_label_is_muted_and_padded_and_a_placeholder_is_muted() {
        let theme = Theme::cyber();
        let fact = MemberFact {
            label: Some("Cost"),
            value: "$1.24".into(),
            muted: false,
        };
        let line = fact_line(&fact, 40, &theme);
        let text: String = line
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert_eq!(text, "Cost     $1.24");
        assert_eq!(line.spans[0].style.fg, Some(theme.colors.muted));
        assert_eq!(line.spans[2].style.fg, Some(theme.colors.text));

        let unpriced = MemberFact {
            value: "Not priced".into(),
            muted: true,
            ..fact
        };
        let line = fact_line(&unpriced, 40, &theme);
        assert_eq!(line.spans[2].style.fg, Some(theme.colors.muted));
        let alone = MemberFact {
            label: None,
            ..unpriced
        };
        let line = fact_line(&alone, 40, &theme);
        assert_eq!(line.spans.len(), 1);
        assert_eq!(line.spans[0].style.fg, Some(theme.colors.muted));
    }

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
