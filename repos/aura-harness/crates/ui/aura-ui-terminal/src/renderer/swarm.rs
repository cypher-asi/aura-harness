//! The chat panel's SWARM tab. A front end that draws canvases itself
//! gets the cells blank and marked, and draws the swarm there
//! (`aura-desktop` `canvas::swarm`). A terminal shows it as text instead,
//! the levels from the top down, since a tree of boxes with work moving
//! between them doesn't read in cells:
//!
//! ```text
//!  MAIN      ● main · 3 landed
//!              ✓ 9f8e7d6 aura/fix-parser
//!  RUNNER    ◐ merge-leader · 1 running · 2 queued
//!              ◐ q12 aura/lexer
//!  ACTIVE    ◐ coordinator · COO2 · 2 tasks
//!            ● rust-engineer #372 · RUS372 · idle
//!  ARCHIVED  5 agents
//! ```

use super::chrome::body_block;
use super::side_list::render_empty;
use crate::app::swarm::model::{Level, Standing, SwarmModel, SwarmObject};
use crate::app::swarm::slots::{SlotState, SwarmSlot, SLOTS_SHOWN};
use crate::canvas::viewport::Viewport;
use crate::components::StatusDot;
use crate::design::{heading_text, item_text};
use crate::{App, Theme};
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

/// Columns of a level's label in the text, its padding included.
const LABEL_COLUMNS: usize = 10;

/// Draw the SWARM tab in `area`, the chat panel below its header bar.
pub(super) fn render_swarm(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let block = body_block(app.host_chrome(), theme);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    clear_chat_layout(app, inner);
    app.refresh_swarm();
    // A view over the chat covers the swarm: nothing is left for the
    // front end to draw under it.
    if app.detail_view().is_some() {
        app.swarm_mut().set_view(None, false);
        return;
    }
    if app.swarm().model().objects.is_empty() {
        app.swarm_mut().set_view(None, false);
        render_empty(frame, inner, "No channel open.", theme);
        return;
    }
    if app.host_canvas() {
        app.swarm_mut().set_view(Some(inner), true);
        Viewport::mark_hosted(frame.buffer_mut(), inner);
        return;
    }
    app.swarm_mut().set_view(None, false);
    let lines = swarm_text(app.swarm().model(), theme);
    frame.render_widget(Paragraph::new(lines), inner);
}

/// Nothing of the conversation is on screen to click or select.
fn clear_chat_layout(app: &mut App, inner: Rect) {
    app.set_chat_layout(Vec::new(), 0);
    app.set_chat_images(Vec::new());
    app.set_chat_code_copies(Vec::new());
    app.clear_chat_links();
    app.set_chat_width(inner.width);
    app.set_chat_text_area(inner);
}

/// The swarm as text: each level from the top down, its label then its
/// objects one a line; the archived agents only counted.
pub(crate) fn swarm_text(model: &SwarmModel, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = vec![Line::default()];
    for level in Level::BOTTOM_UP.into_iter().rev() {
        let objects: Vec<&SwarmObject> = model.level(level).collect();
        if objects.is_empty() {
            continue;
        }
        let label = format!(" {:<width$}", level.label(), width = LABEL_COLUMNS - 1);
        if level == Level::Archived {
            let count = model.archived;
            let agents = if count == 1 { "agent" } else { "agents" };
            lines.push(Line::from(vec![
                Span::styled(label, heading_text(theme)),
                Span::styled(format!("{count} {agents}"), item_text(theme)),
            ]));
            continue;
        }
        for (at, object) in objects.into_iter().enumerate() {
            let lead = if at == 0 {
                label.clone()
            } else {
                " ".repeat(LABEL_COLUMNS)
            };
            lines.push(object_line(lead, object, theme));
            // Main's commits and the runner's merges; an agent's work is
            // its count.
            if matches!(level, Level::Main | Level::Runner) {
                let shown = object.slots.iter().take(SLOTS_SHOWN);
                lines.extend(shown.map(|slot| slot_line(slot, theme)));
            }
        }
    }
    lines
}

fn slot_line(slot: &SwarmSlot, theme: &Theme) -> Line<'static> {
    let colors = &theme.colors;
    let (glyph, color) = match slot.state {
        SlotState::Running => ("◐", colors.success),
        SlotState::Waiting => ("●", colors.muted),
        SlotState::Merged => ("✓", colors.success),
        SlotState::Failed => ("✗", colors.error),
    };
    Line::from(vec![
        Span::raw(" ".repeat(LABEL_COLUMNS + 2)),
        Span::styled(glyph, Style::default().fg(color)),
        Span::raw(" "),
        Span::styled(slot.label.clone(), item_text(theme)),
    ])
}

fn object_line(lead: String, object: &SwarmObject, theme: &Theme) -> Line<'static> {
    let dot = match object.standing {
        Standing::Idle => StatusDot::Ok,
        Standing::Busy => StatusDot::Busy,
        Standing::Failing => StatusDot::Failed,
        Standing::Gone => StatusDot::Off,
    };
    let mut spans = vec![
        Span::styled(lead, heading_text(theme)),
        dot.span(theme),
        Span::raw(" "),
        Span::styled(object.title.clone(), item_text(theme)),
    ];
    if !object.subtitle.is_empty() {
        spans.push(Span::styled(
            format!(" · {}", object.subtitle),
            Style::default().fg(theme.colors.muted),
        ));
    }
    Line::from(spans)
}
