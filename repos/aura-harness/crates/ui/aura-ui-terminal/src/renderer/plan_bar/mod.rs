//! The plan bar, straight under the Chat body: the plan the agent on
//! screen works to, on one row shared by the to-do drawer, the benchmark
//! panel and the queued messages under it, and there whether or not any
//! of those show. It sits in the same column of borders: the Chat body's
//! bottom border is the line above it, its own bottom border the line
//! above whatever comes next.
//!
//! ```text
//! ├──────────────────────────────────────────────┤
//! │ ▤ Fix the footer links                   3/5 │
//! │   plan · building                            │
//! ├──────────────────────────────────────────────┤
//! │  ⬢ Working on 2 active · 1 done           —  │
//! ```
//!
//! Its two rows give the plan's name and progress, then `plan`, with
//! where the software factory stands when it builds it. Under the
//! pointer both take the hover color; a click opens the plan over the
//! chat. The bar records where it went on the [`App`] for the mouse.

use super::chrome::border_color;
use super::hud::truncate;
use super::input::join_divider;
use super::text::display_width;
use crate::events::PlanView;
use crate::{App, Theme};
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
    Frame,
};

/// The plan row's mark.
const MARK: &str = "▤";
/// Rows the plan takes: its name, then where the factory stands with it.
const PLAN_ROWS: u16 = 2;
/// Rows the border adds: only the bottom one, since the Chat body's
/// bottom border sits on top.
const BORDER_ROWS: u16 = 1;

/// Rows the bar wants: its two and its bottom border while there is a
/// plan to show, else none.
#[must_use]
pub(super) fn height(app: &App) -> u16 {
    if app.plan_bar_plan().is_some() {
        PLAN_ROWS + BORDER_ROWS
    } else {
        0
    }
}

/// Render the bar into `area`, which [`height`] sized, and record where
/// its rows went, with the plan's path. A screen too short for it draws
/// the rows that fit above the border.
pub(super) fn render(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let Some(plan) = app.plan_bar_plan() else {
        app.set_plan_bar_row(None);
        return;
    };
    if area.height < BORDER_ROWS + 1 || area.width < 6 {
        app.set_plan_bar_row(None);
        return;
    }
    let block = Block::default()
        .borders(Borders::LEFT | Borders::RIGHT | Borders::BOTTOM)
        .border_style(Style::default().fg(border_color(theme)));
    let inner = block.inner(area);
    // A column clear of each border.
    let lines = plan_lines(plan, usize::from(inner.width.saturating_sub(2)), theme);
    let path = plan.path.clone();
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    join_divider(frame, area);
    let lit = app
        .plan_bar_hovered()
        .then(|| Style::default().bg(theme.colors.surface_hover));
    for (mut line, y) in lines.into_iter().zip(inner.y..inner.bottom()) {
        line.spans.insert(0, Span::raw(" "));
        let paragraph = Paragraph::new(line);
        let paragraph = match lit {
            Some(bg) => paragraph.style(bg),
            None => paragraph,
        };
        frame.render_widget(
            paragraph,
            Rect {
                y,
                height: 1,
                ..inner
            },
        );
    }
    app.set_plan_bar_row(Some((inner, path)));
}

/// The plan's two rows, each at most `room` columns wide: its mark, name
/// and progress, then `plan`, with the factory's stage when it builds it.
fn plan_lines(plan: &PlanView, room: usize, theme: &Theme) -> [Line<'static>; 2] {
    let colors = &theme.colors;
    let (closed, total) = plan.progress();
    let count = format!("{closed}/{total}");
    let name_room = room.saturating_sub(display_width(MARK) + 1 + count.len() + 2);
    let name = truncate(&plan.name, name_room);
    let fill =
        room.saturating_sub(display_width(MARK) + 1 + display_width(&name) + count.len() + 1);
    let first = Line::from(vec![
        Span::styled(format!("{MARK} "), Style::default().fg(colors.faint)),
        Span::styled(name, crate::components::content_text(theme)),
        Span::raw(" ".repeat(fill)),
        Span::styled(count, Style::default().fg(colors.muted)),
    ]);
    let detail = match plan.stage.as_deref() {
        Some(stage) => format!("plan · {}", stage.to_lowercase()),
        None => "plan".to_string(),
    };
    let second = Line::from(vec![
        Span::raw(" ".repeat(display_width(MARK) + 1)),
        Span::styled(
            truncate(&detail, room.saturating_sub(2)),
            crate::components::list_secondary(theme),
        ),
    ]);
    [first, second]
}

#[cfg(test)]
mod tests;
