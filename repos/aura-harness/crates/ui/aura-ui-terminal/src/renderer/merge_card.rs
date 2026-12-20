//! The hover card of a merge, open while the pointer is on an entry's
//! title in QUEUE or a landed merge's name in HISTORY
//! (`app::apps::channels::merge_card`). It is the member card's popup:
//! the same frame (`hover_card`), standing left of the panel, its right
//! edge a column short of the rows and its top on the entry's row,
//! inside the screen, under the menus and modals. What it says is laid
//! out by `channel_queue::card`: the todos the merge delivers, its
//! commits, then its PR, branch, owner, timings, merge commit, runner
//! and why it failed.
//!
//! Everything on it is what the app already holds: the queue's view of
//! the entry (its commits and linked todos recorded when it was queued)
//! and the todo lists of the agents it has open. Nothing is asked for
//! on hover. Its times read at the frame's clock.

use super::channel_queue::{merge_card_lines, MergeCard};
use super::hover_card::{self, FRAME_COLUMNS, FRAME_ROWS};
use crate::events::MergeStateView;
use crate::{App, Theme};
use chrono::Local;
use ratatui::{layout::Rect, Frame};

/// Draw the card of the merge whose title the pointer is on, when no
/// modal hides it. Returns where it was drawn.
pub(super) fn render(frame: &mut Frame, app: &App, theme: &Theme) -> Option<Rect> {
    if app.modal().is_some() {
        return None;
    }
    let spot = app.hovered_merge_card()?;
    let entry = spot.entry;
    let todos = app.merge_card_todos(entry);
    let owner = app.queue_owner(entry).map(|owner| owner.code);
    let running = app.open_channel_queue().map_or(0, |queue| {
        (queue.entries.iter())
            .filter(|entry| entry.state == MergeStateView::Running)
            .count()
    });
    let card = MergeCard {
        entry,
        todos: &todos,
        owner: owner.as_deref(),
        running,
        now: Local::now(),
        host_icons: app.host_icons(),
    };
    let screen = frame.area();
    let width = hover_card::width_left_of(screen, spot.rows);
    let mut lines = merge_card_lines(&card, width - FRAME_COLUMNS, theme);
    lines.truncate(usize::from(screen.height).saturating_sub(FRAME_ROWS));
    let size = (
        u16::try_from(width).unwrap_or(u16::MAX),
        hover_card::height_of(lines.len()),
    );
    let area = hover_card::left_of(screen, (spot.row, spot.rows), size);
    hover_card::draw(frame, area, lines, app, theme);
    Some(area)
}
