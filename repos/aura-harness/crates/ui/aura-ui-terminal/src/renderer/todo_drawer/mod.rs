//! The to-do drawer, between the Chat body and the input, in the same
//! column of borders: the Chat body's bottom border is the line above it,
//! its own bottom border the line above whatever comes next.
//!
//! ```text
//! ├──────────────────────────────────────────────┤
//! │  ⬢ Working on 2 active · 1 done           —  │
//! │ ◐ Write the lexer                            │
//! │   FEN6 · working 4m                          │
//! │ ☐ Run the tests                              │
//! │   REV6 · idle                                │
//! │ ▸ Finished to-dos  1                         │
//! ├──────────────────────────────────────────────┤
//! │  → Add a follow-up                           │
//! ```
//!
//! The header keeps the side padding of a panel's headings, the items a
//! list's column at the left, and neither a blank row on top: the drawer
//! is as tall as its rows.
//!
//! The header counts the items still open and those done, then a toggle,
//! `—` to fold the drawer to the header, `+` to open it. Folded, the item
//! in progress follows the count, so the current step stays in sight.
//! Open, each item still open takes two rows, as a member does on the
//! side panel: its text, then in gray the agent it was given to and how
//! that agent is doing ([`rows`]). Closed items only show under the
//! "Finished to-dos" row, once it is opened. Past [`MAX_TODO_ROWS`] rows,
//! or past the rows the screen leaves it, the items on screen start at
//! the item in progress so it stays in view, keep the history row, and a
//! `+N more` row counts the rest. A click on it (or `Alt+M`) loads the
//! next page of items still open (`App::load_more_todos`): the drawer then
//! lists them in order, a window of at most [`rows::MAX_LOADED_ROWS`] rows
//! the wheel and `Alt+PgUp`/`PgDn` scroll, with `+N more` after the last
//! one loaded while some are left. An opened history starts them at its
//! own row instead, and the wheel scrolls them from there. Only the
//! entries on screen are laid out.
//!
//! The drawer records where it drew its header, its history row, each
//! item and the rows the wheel scrolls on the [`App`] for the mouse.

mod plan_row;
mod rows;

use super::chrome::{border_color, PAD_SIDE};
use super::hud::truncate;
use super::input::join_divider;
use super::list_drawer::{self, HeaderCells};
use super::text::display_width;
use crate::app::{AppState, PanelFocus};
use crate::events::TodoState;
use crate::{App, Theme};
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
    Frame,
};

/// The maximize button's glyph, `⤡` while maximized, and its color:
/// `foreground` under the pointer, else `muted`.
fn maximize_button(app: &App, theme: &Theme) -> (&'static str, ratatui::style::Color) {
    let glyph = if app.todo_drawer_maximized() {
        RESTORE_GLYPH
    } else {
        MAXIMIZE_GLYPH
    };
    let color = if app.todo_maximize_tooltip().is_some() {
        theme.colors.foreground
    } else {
        theme.colors.muted
    };
    (glyph, color)
}

/// The maximize button, and the same while maximized.
const MAXIMIZE_GLYPH: &str = "⤢";
const RESTORE_GLYPH: &str = "⤡";

/// Rows the border adds: only the bottom one, since the Chat body's
/// bottom border sits on top.
const BORDER_ROWS: u16 = 1;
/// Narrowest the item in progress is shown in a folded header; narrower
/// room leaves it out.
const MIN_FOLDED_TEXT: usize = 8;

/// Rows the drawer wants: none when it has nothing to show, the header
/// alone when folded, else the header, the rows of the items on screen
/// and a `+N more` row when some are hidden.
#[must_use]
pub(super) fn height(app: &App) -> u16 {
    if !app.todo_drawer_shown() {
        return 0;
    }
    if app.todo_drawer_folded() {
        return BORDER_ROWS + 1;
    }
    // As tall as the chat panel lets it be.
    if app.todo_drawer_maximized() {
        return u16::MAX;
    }
    // Mid-gesture the wheel's panel keeps its place, whatever the list did.
    if let Some(held) = app.todo_drawer_height_held() {
        return held;
    }
    let entries = rows::entries(app);
    let fitted = rows::fit_drawer(app, &entries, usize::MAX);
    u16::try_from(fitted.rows)
        .unwrap_or(u16::MAX)
        .saturating_add(BORDER_ROWS + 1)
}

/// Render the drawer into `area`, which [`height`] sized, and record
/// where its header went.
pub(super) fn render(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    if !app.todo_drawer_shown() || area.height < BORDER_ROWS + 1 || area.width < 6 {
        forget_rows(app);
        app.set_todo_drawer_header(None);
        app.note_todo_drawer_height(0);
        return;
    }
    app.note_todo_drawer_height(area.height);
    let block = Block::default()
        .borders(Borders::LEFT | Borders::RIGHT | Borders::BOTTOM)
        .border_style(Style::default().fg(border_color(app.focus() == PanelFocus::Chat, theme)));
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    join_divider(frame, area);

    let header = Rect { height: 1, ..inner };
    let room = usize::from(inner.height.saturating_sub(1));
    load_while_maximized(app, false);
    let hidden = rows::fit_drawer(app, &rows::entries(app), room).hidden;
    let (line, cells) = header_line(app, inner.width, hidden, theme);
    frame.render_widget(Paragraph::new(line), header);
    app.set_todo_drawer_header(Some(header));
    let more = cells.more.map(|cell| list_drawer::cell_at(header, cell));
    let maximize = cells
        .buttons
        .first()
        .map(|&x| list_drawer::cell_at(header, (x, 1)));
    app.set_todo_maximize_cell(maximize);

    if app.todo_drawer_folded() || room == 0 {
        forget_rows(app);
        app.note_todo_more(None);
        return;
    }
    draw_rows(frame, app, (header, inner.bottom(), room), theme);
    app.note_todo_more(more);
    draw_maximize_tooltip(frame, app, area, theme);
}

/// The maximize button's name under it while the pointer is over it,
/// shaded as a hovered button, as a panel header's icon tabs show theirs.
fn draw_maximize_tooltip(frame: &mut Frame, app: &App, area: Rect, theme: &Theme) {
    let Some((cell, name)) = app.todo_maximize_tooltip() else {
        return;
    };
    let row = cell.y + 1;
    if row >= area.bottom() {
        return;
    }
    let text = format!(" {name} ");
    let width = u16::try_from(display_width(&text))
        .unwrap_or(u16::MAX)
        .min(cell.right().saturating_sub(area.x));
    let tip = Rect::new(cell.right().saturating_sub(width), row, width, 1);
    let style = Style::default()
        .bg(theme.colors.surface_hover)
        .fg(theme.colors.foreground);
    frame.render_widget(Paragraph::new(Line::from(Span::styled(text, style))), tip);
}

/// Nothing under the header was drawn: no history row, items or rows to
/// scroll for the mouse.
fn forget_rows(app: &mut App) {
    app.set_todo_history_row(None);
    app.set_todo_item_hits(Vec::new());
    let first = app.todo_history_scroll();
    app.set_todo_history_scroll(first, None);
    app.note_todo_window((first, 0, 0), None);
}

/// Draw the rows under `header`, down to `bottom`, at most `room` of
/// them, and record where the history row, each item and the rows the
/// wheel scrolls went. Only the entries on screen are laid out, however
/// many the list has. The item under the pointer fills both its rows.
fn draw_rows(
    frame: &mut Frame,
    app: &mut App,
    (header, bottom, room): (Rect, u16, usize),
    theme: &Theme,
) {
    let entries = rows::entries(app);
    let rows::Fitted { shown, scrolls, .. } = rows::fit_drawer(app, &entries, room);
    // A column clear of each border.
    let text_room = usize::from(header.width.saturating_sub(2));
    let hovered = app.todo_hovered_item();
    let mut drawn = Drawn::new(header);
    for &index in &shown {
        let entry = entries[index];
        let lit = match entry {
            rows::Entry::Open(_) | rows::Entry::Closed(_) => hovered == Some(drawn.hits.len()),
            rows::Entry::Plan(_) => app.todo_plan_hovered(),
            rows::Entry::History(_) => false,
        };
        let lines = rows::entry_lines(app, entry, text_room, theme);
        let area = drawn.entry(frame, lines, bottom, lit.then_some(theme));
        drawn.note(entry, area);
    }
    // Every row under the header, so the wheel over a blank last row still
    // scrolls the drawer.
    let scroll_rows = scrolls.then(|| Rect {
        y: header.y + 1,
        height: bottom.saturating_sub(header.y + 1),
        ..header
    });
    // The wheel moves on from where the window was drawn, not from past
    // its end; a history that fits keeps its start for when it no longer
    // does.
    let first = if scrolls {
        shown.first().copied().unwrap_or(0)
    } else {
        app.todo_history_scroll()
    };
    let is_open = |at: &usize| matches!(entries[*at], rows::Entry::Open(_));
    let open = shown.iter().filter(|at| is_open(at)).count();
    // The last open item loaded is on screen: the next page is due.
    let at_end = shown.iter().rev().find(|at| is_open(at))
        == (0..entries.len()).rev().find(is_open).as_ref();
    let window_first = shown.first().copied().unwrap_or(0);
    app.set_todo_history_scroll(first, scroll_rows);
    app.note_todo_window((window_first, open, shown.len()), None);
    app.set_todo_item_hits(drawn.hits);
    app.set_todo_history_row(drawn.history);
    app.set_todo_plan_row(drawn.plan);
    load_while_maximized(app, at_end);
}

/// Maximized, the whole list is reached by scrolling: a first page loads
/// at once, and the next each time the last item loaded is on screen
/// (`more_shown`), drawn from the next frame on.
fn load_while_maximized(app: &mut App, more_shown: bool) {
    if !app.todo_drawer_maximized() {
        return;
    }
    let first = app.todo_loaded().is_none();
    let loaded = (first || more_shown) && app.load_more_todos();
    if loaded && !first {
        app.request_redraw();
    }
}

/// Where the drawer's rows went as they were drawn.
struct Drawn {
    header: Rect,
    /// The next row to draw on
    y: u16,
    history: Option<Rect>,
    /// The plan row and the plan's path
    plan: Option<(Rect, String)>,
    hits: Vec<(Rect, Option<String>)>,
}

impl Drawn {
    fn new(header: Rect) -> Self {
        Self {
            header,
            y: header.y + 1,
            history: None,
            plan: None,
            hits: Vec::new(),
        }
    }

    /// Note where `entry` went: the history row or an item.
    fn note(&mut self, entry: rows::Entry<'_>, area: Option<Rect>) {
        match entry {
            rows::Entry::History(_) => self.history = area,
            rows::Entry::Plan(plan) => self.plan = area.map(|area| (area, plan.path.clone())),
            rows::Entry::Open(todo) | rows::Entry::Closed(todo) => {
                if let Some(area) = area {
                    self.hits.push((area, todo.assignee.clone()));
                }
            }
        }
    }

    /// Draw an entry's `lines`, each after a space, those that fit above
    /// `bottom` (past it are the border and the input): an entry the
    /// screen cuts short keeps its first rows. Returns where it went,
    /// `None` when nothing of it fit. With `lit`'s theme the pointer is on
    /// it: every row of it takes the hover color, as on MEMBERS.
    fn entry(
        &mut self,
        frame: &mut Frame,
        lines: Vec<Line<'static>>,
        bottom: u16,
        lit: Option<&Theme>,
    ) -> Option<Rect> {
        let top = self.y;
        let bg = lit.map(|theme| Style::default().bg(theme.colors.surface_hover));
        for mut line in lines {
            if self.y >= bottom {
                break;
            }
            line.spans.insert(0, Span::raw(" "));
            let paragraph = Paragraph::new(line);
            let paragraph = match bg {
                Some(bg) => paragraph.style(bg),
                None => paragraph,
            };
            let row = Rect {
                y: self.y,
                ..self.header
            };
            frame.render_widget(paragraph, row);
            self.y += 1;
        }
        (self.y > top).then(|| Rect {
            y: top,
            height: self.y - top,
            ..self.header
        })
    }
}

/// `  ⬢ Working on 2 active · 5 done` at the left, with the item in
/// progress when folded; at the right `+N more` while items are left out,
/// then the maximize button (`⤢`, `⤡` while maximized) and the fold
/// toggle ([`list_drawer::Header`]). Also returns where those went.
fn header_line(
    app: &App,
    width: u16,
    hidden: usize,
    theme: &Theme,
) -> (Line<'static>, HeaderCells) {
    let working = app.state() == AppState::Processing;
    let shimmer = (working && theme.animate_spinners).then(|| app.animation_frame());
    let pad = " ".repeat(usize::from(PAD_SIDE));
    let mut lead = vec![Span::raw(pad)];
    lead.extend(rows::count_spans(app, theme, working, shimmer));
    let folded = app.todo_drawer_folded();
    let toggle = if folded { "+" } else { "—" };
    let toggle_color = if app.todo_drawer_hovered() {
        theme.colors.foreground
    } else {
        theme.colors.muted
    };
    let (maximize, maximize_color) = maximize_button(app, theme);
    let buttons = [(maximize, maximize_color), (toggle, toggle_color)];
    let more = (!folded && hidden > 0)
        .then_some(hidden)
        .map(|hidden| (hidden, app.todo_more_hovered()));
    // The buttons, a space each, the pad, and `+N more` with its gap.
    let tail = buttons.len() * 2
        + usize::from(PAD_SIDE)
        + more.map_or(0, |(hidden, _)| list_drawer::more_label(hidden).len() + 2);
    let current = app
        .hud()
        .todos
        .iter()
        .find(|todo| todo.state == TodoState::InProgress)
        .filter(|_| folded);
    if let Some(todo) = current {
        let room = usize::from(width).saturating_sub(list_drawer::used(&lead) + 2 + tail);
        if room >= MIN_FOLDED_TEXT {
            lead.push(Span::raw("  "));
            lead.push(Span::styled(
                truncate(&todo.content.replace('\n', " "), room),
                Style::default().fg(theme.colors.muted),
            ));
        }
    }
    let header = list_drawer::Header {
        lead,
        more,
        buttons: &buttons,
    };
    header.line(width, theme)
}

#[cfg(test)]
mod tests;
