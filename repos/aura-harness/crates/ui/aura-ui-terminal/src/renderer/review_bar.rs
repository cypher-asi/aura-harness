//! The review bar, right above the plan bar under the Chat body of a
//! channel's coordinator: each plan waiting for the user's review
//! (`/plan <request>`), newest first, with its buttons.
//!
//! ```text
//! ├──────────────────────────────────────────────┤
//! │ ●  Plan for review · RUS478 · Login form — proceed?
//! │    Open plan   Edit   Proceed   Cancel        │
//! ├──────────────────────────────────────────────┤
//! ```
//!
//! While its member revises a plan, the first row says so and every
//! button but Open plan is dimmed. A Cancel pressed once reads `Cancel?`
//! in the error color until it is pressed again. At most [`SHOWN`] plans
//! are listed; a last row counts the rest. The bar records its buttons'
//! cells on the [`App`] for the mouse.

use super::chrome::stacked_block;
use super::input::join_divider;
use crate::app::ReviewAction;
use crate::components::list_secondary;
use crate::events::PlanReviewView;
use crate::{App, Theme};
use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
    Frame,
};

/// Plans listed at most; the rest are counted.
const SHOWN: usize = 3;

/// Rows the border adds: only the bottom one.
const BORDER_ROWS: u16 = 1;

/// Columns before a plan's text and its buttons, the dot's and its gap.
const INDENT: u16 = 3;

/// Columns between two buttons.
const GAP: u16 = 3;

/// Rows the bar wants: two per plan listed, one for the rest, and the
/// border. None when no plan waits in the chat on screen.
#[must_use]
pub(super) fn height(app: &App) -> u16 {
    let count = app.chat_plan_reviews().len();
    if count == 0 {
        return 0;
    }
    let more = u16::from(count > SHOWN);
    let listed = u16::try_from(count.min(SHOWN)).unwrap_or(0);
    listed * 2 + more + BORDER_ROWS
}

/// The first row of `review`: what waits, and whose it is.
#[must_use]
pub(crate) fn heading(review: &PlanReviewView) -> String {
    if review.revising {
        format!("{} is revising its plan…", review.code)
    } else {
        format!(
            "Plan for review · {} · {} — proceed?",
            review.code, review.name
        )
    }
}

/// The input box's title while it holds the plan of `code` for editing.
#[must_use]
pub(crate) fn editing_title(code: &str, color: Color) -> Line<'static> {
    Line::from(Span::styled(
        format!(" Editing {code}'s plan: Enter proceeds with your edits · Esc stops editing "),
        Style::default().fg(color),
    ))
}

/// Render the bar into `area`, which [`height`] sized, and record where
/// its buttons went. A screen too short for it draws what fits.
pub(super) fn render(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let reviews = app.chat_plan_reviews().to_vec();
    if reviews.is_empty() || area.height <= BORDER_ROWS || area.width < 12 {
        app.set_review_buttons(Vec::new());
        return;
    }
    let block = stacked_block(theme);
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    join_divider(frame, area, theme);
    let armed = app.armed_review_cancel().map(str::to_string);
    let mut buttons = Vec::new();
    let mut rows = inner.y..inner.bottom();
    for review in reviews.iter().take(SHOWN) {
        let Some(y) = rows.next() else { break };
        draw(frame, inner, y, heading_line(review, theme));
        let Some(y) = rows.next() else { break };
        let (line, hits) = button_row(review, armed.as_deref(), inner.x + INDENT, theme);
        draw(frame, inner, y, line);
        buttons.extend(hits.into_iter().map(|(x, width, action)| {
            let area = Rect::new(x, y, width, 1).intersection(inner);
            (area, review.member.clone(), action)
        }));
    }
    if let (Some(y), Some(rest)) = (rows.next(), reviews.len().checked_sub(SHOWN)) {
        let more = format!("{}+{rest} more waiting", " ".repeat(usize::from(INDENT)));
        let style = list_secondary(theme);
        draw(frame, inner, y, Line::from(Span::styled(more, style)));
    }
    app.set_review_buttons(buttons);
}

fn draw(frame: &mut Frame, inner: Rect, y: u16, line: Line<'static>) {
    let row = Rect {
        y,
        height: 1,
        ..inner
    };
    frame.render_widget(Paragraph::new(line), row);
}

/// The first row: a dot, then [`heading`].
fn heading_line(review: &PlanReviewView, theme: &Theme) -> Line<'static> {
    let dot = if review.revising { "○" } else { "●" };
    let dot_style = if review.revising {
        list_secondary(theme)
    } else {
        Style::default().fg(theme.colors.warning)
    };
    Line::from(vec![
        Span::styled(format!("{dot}  "), dot_style),
        Span::styled(heading(review), Style::default().fg(theme.colors.text)),
    ])
}

/// The buttons of `review`, starting at column `x`, with each one's
/// column, width and action. `armed` names the member whose Cancel was
/// pressed once.
fn button_row(
    review: &PlanReviewView,
    armed: Option<&str>,
    x: u16,
    theme: &Theme,
) -> (Line<'static>, Vec<(u16, u16, ReviewAction)>) {
    let mut spans = vec![Span::raw(" ".repeat(usize::from(INDENT)))];
    let mut hits = Vec::new();
    let mut at = x;
    for action in ReviewAction::ALL {
        let armed = action == ReviewAction::Cancel && armed == Some(review.member.as_str());
        let label = if armed { "Cancel?" } else { action.label() };
        let width = u16::try_from(label.chars().count()).unwrap_or(u16::MAX);
        let style = button_style(action, review.revising, armed, theme);
        spans.push(Span::styled(label.to_string(), style));
        spans.push(Span::raw(" ".repeat(usize::from(GAP))));
        hits.push((at, width, action));
        at = at.saturating_add(width + GAP);
    }
    (Line::from(spans), hits)
}

fn button_style(action: ReviewAction, revising: bool, armed: bool, theme: &Theme) -> Style {
    if revising && !action.while_revising() {
        return list_secondary(theme);
    }
    let color = match action {
        ReviewAction::Proceed => theme.colors.success,
        ReviewAction::Cancel if armed => theme.colors.error,
        _ => theme.colors.text,
    };
    Style::default()
        .fg(color)
        .add_modifier(Modifier::UNDERLINED)
}
