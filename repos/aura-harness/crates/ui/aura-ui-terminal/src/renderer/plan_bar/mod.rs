//! The plan bar, straight under the Chat body: the plan the agent on
//! screen works to, on one row shared by the to-do drawer, the benchmark
//! panel and the queued messages under it, and there whether or not any
//! of those show. It sits in the same column of borders: the Chat body's
//! bottom border is the line above it, its own bottom border the line
//! above whatever comes next.
//!
//! ```text
//! ├──────────────────────────────────────────────┤
//! │ ●  Fix the footer links                  3/5 │
//! │    plan · building                           │
//! ├──────────────────────────────────────────────┤
//! │ ▾  Working on 2 active · 1 done           —  │
//! ```
//!
//! Its two rows give the plan's name and progress, then `plan`, with
//! where the software factory stands when it builds it. Under the
//! pointer both take the hover color; a click opens the plan over the
//! chat. The bar records where it went on the [`App`] for the mouse.

use super::chrome::border_color;
use super::input::join_divider;
use crate::components::{
    cell_style, content_text, detail_row, list_secondary, wrap_name, wrapped_list_row, CellState,
    StatusDot, StatusIcon,
};
use crate::events::PlanView;
use crate::{App, Theme};
use ratatui::{
    layout::Rect,
    style::Style,
    text::Line,
    widgets::{Block, Borders, Clear, Paragraph},
    Frame,
};

/// Rows the border adds: only the bottom one, since the Chat body's
/// bottom border sits on top.
const BORDER_ROWS: u16 = 1;

/// Rows the bar wants for a column `width` wide: the name, wrapped, then
/// where the factory stands with it, and the bottom border. None when
/// there is no plan to show.
#[must_use]
pub(super) fn height(app: &App, width: u16) -> u16 {
    let Some(plan) = app.plan_bar_plan() else {
        return 0;
    };
    let rows = row_count(plan, usize::from(width.saturating_sub(2)));
    u16::try_from(rows).unwrap_or(u16::MAX) + BORDER_ROWS
}

/// Name rows plus the detail row. The progress keeps the same room on
/// every name row, so a long name wraps once.
fn row_count(plan: &PlanView, width: usize) -> usize {
    let (closed, total) = plan.progress();
    let end = format!("{closed}/{total}").len() + 2;
    wrap_name(width, 0, &plan.name, end).len() + 1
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
    let lines = plan_lines(
        plan,
        usize::from(inner.width),
        theme,
        app.plan_bar_hovered(),
    );
    let path = plan.path.clone();
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    join_divider(frame, area);
    let lit = app
        .plan_bar_hovered()
        .then(|| Style::default().bg(theme.colors.surface_hover));
    for (line, y) in lines.into_iter().zip(inner.y..inner.bottom()) {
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

/// The plan's rows, each `width` columns wide: a dot, since a click opens
/// the plan and does not fold a list, then the name wrapped under itself
/// with the progress at the right of the first row, then `plan`.
fn plan_lines(plan: &PlanView, width: usize, theme: &Theme, hovered: bool) -> Vec<Line<'static>> {
    let (closed, total) = plan.progress();
    let count = format!("{closed}/{total}");
    let dot = StatusDot::Waiting;
    let icon = StatusIcon::new(dot.glyph(), dot.color(theme));
    let cell = cell_style(theme, CellState::of(false, hovered), content_text(theme));
    let names = wrap_name(width, 0, &plan.name, count.len() + 2);
    let mut lines = wrapped_list_row(width, 0, icon, &names, cell, Some(&count));
    let detail = match plan.stage.as_deref() {
        Some(stage) => format!("plan · {}", stage.to_lowercase()),
        None => "plan".to_string(),
    };
    let bg = hovered.then_some(theme.colors.surface_hover);
    lines.push(detail_row(
        width,
        "",
        &detail,
        (bg, list_secondary(theme)),
        theme,
    ));
    lines
}

#[cfg(test)]
mod tests;
