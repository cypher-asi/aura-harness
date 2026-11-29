//! What an open workflow shows in the main area: its canvas.
//!
//! This is the seam the workflow canvas plugs into: WORKFLOWS opens a
//! workflow ([`App::open_workflow`]), and while it is open
//! ([`App::workflow_draws_center`]) the chat panel hands its body to
//! [`render_workflow`]. Until the canvas lands, it shows the workflow's
//! name, what starts it and how many steps it has.

use super::agents::{ignition_text, last_run_text, next_run_text};
use super::chrome::{body_block, pad_sides, pad_top};
use crate::{App, Theme};
use chrono::Local;
use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::Line,
    widgets::{Paragraph, Wrap},
    Frame,
};

/// Draw the open workflow into `area`, the chat panel below its header
/// bar.
pub(super) fn render_workflow(
    frame: &mut Frame,
    area: Rect,
    app: &mut App,
    theme: &Theme,
    is_focused: bool,
) {
    let block = body_block((is_focused, app.host_chrome()), theme);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    // Nothing of the conversation is on screen to click or select.
    app.set_chat_layout(Vec::new(), 0);
    app.set_chat_images(Vec::new());
    app.set_chat_code_copies(Vec::new());
    app.clear_chat_links();
    app.set_chat_width(inner.width);
    app.set_chat_text_area(inner);
    let padded = pad_sides(pad_top(inner));
    let Some(row) = app.open_workflow_id().and_then(|id| app.workflow(id)) else {
        return;
    };
    let now = Local::now();
    let muted = Style::default().fg(theme.colors.muted);
    let lines = vec![
        Line::styled(
            row.name.clone(),
            Style::default()
                .fg(theme.colors.foreground)
                .add_modifier(Modifier::BOLD),
        ),
        Line::styled(
            format!("{} · {}", ignition_text(row), next_run_text(row, &now)),
            muted,
        ),
        Line::styled(last_run_text(row, &now), muted),
        Line::default(),
        Line::styled("The workflow canvas is coming here.", muted),
    ];
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), padded);
}
