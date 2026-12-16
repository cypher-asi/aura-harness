//! The chat panel's SWARM tab: under a strip that switches between them
//! ([`strip`]), the open channel's live tree (`app::swarm`) as list rows,
//! or its machines as a graph ([`graph`]).
//!
//! The list is drawn with the shared list rows, so the desktop paints
//! it as it paints MEMBERS and a terminal shows the same rows:
//!
//! ```text
//!  ◐  #zode  Zode website                                   
//!     2 working · 1 idle · 1 testing · 1 queued
//!  ▾  coordinator                                    CO
//!     Idle
//!     ├  ◐  lead                                     LEA1
//!     │     Website · building 2/5
//!     │     ├  ◐  rust-engineer                      RUS3
//!     │     │     Footer · building 3/4 · testing build 40%
//!     │     └  ▸  1 finished
//!     └  ●  rust-engineer                            RUS4
//!           Waiting for sign-in · account unknown
//!  ▸  ARCHIVED                                        2
//! ```
//!
//! Each agent takes two rows: under the guides from what started it, its
//! icon (the spinner while it works or starts, a red dot once it failed,
//! the fold chevron over its children, else its dot), the permanent agent
//! it is an instance of, its cloud and its code; then what it does
//! ([`node::second_row`]). The channel's row sums up its agents and its
//! merge queue. Finished members fold under `N finished`, archived ones
//! under ARCHIVED.
//!
//! No input box sits under the tab: SWARM minimizes it as TERMINAL does,
//! so the body runs down to the footer (see `app::swarm`).

mod graph;
mod node;
mod pen;
mod slot;
mod strip;

use super::chrome::{body_block, Body, ScrollView};
use super::side_list::render_empty;
use crate::app::swarm::rows::SwarmRow;
use crate::app::{ChatTab, HoverTarget, SwarmView};
use crate::components::{CellState, ListHeading};
use crate::view::{ListRow, ListView};
use crate::{App, PaneTab, Theme};
use ratatui::layout::Rect;
use ratatui::Frame;
use std::time::Instant;

/// Draw the SWARM tab in `area`, the chat panel below its header bar.
pub(super) fn render_swarm(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let block = body_block(app.host_chrome(), theme);
    let inner = block.inner(area);
    block.draw(frame.buffer_mut(), area, theme);
    clear_chat_layout(app, inner);
    app.swarm_mut().set_drawn(Vec::new(), Vec::new());
    app.swarm_graph_mut().set_drawn(Vec::new());
    app.set_swarm_strip(Vec::new());
    // A view over the chat covers the tree.
    if app.detail_view().is_some() {
        return;
    }
    if app.open_channel().is_none() {
        render_empty(frame, inner, "No channel open.", theme);
        return;
    }
    app.refresh_swarm();
    let strip = Rect {
        height: inner.height.min(1),
        ..inner
    };
    let below = Rect {
        y: inner.y + strip.height,
        height: inner.height - strip.height,
        ..inner
    };
    match app.swarm_view() {
        SwarmView::List => render_list(frame, (area, below), app, theme),
        SwarmView::Graph => graph::render_graph(frame, below, app, theme),
    }
    strip::render_strip(frame, area, strip, app, theme);
}

/// Draw the tree's rows in `below`, the body under the strip of the
/// panel bordered by `area`.
fn render_list(frame: &mut Frame, (area, below): (Rect, Rect), app: &mut App, theme: &Theme) {
    let body = Body::items(app, (area, below), 2);
    let visible = body.visible();
    let first = app.swarm_mut().sync_scroll(visible);
    let (rows, drawn) = rows_on_screen(app, (body.rows(), first), theme);
    let spans: Vec<usize> = app.swarm().rows().iter().map(|row| row.span()).collect();
    let list = ListView {
        rows,
        first,
        total: spans.len(),
        ..ListView::default()
    };
    let scroll = ScrollView {
        total: spans.iter().sum(),
        visible,
        first: spans.iter().take(first).sum(),
    };
    let tab = PaneTab::Chat(ChatTab::Swarm);
    let lines = body.draw_rows(frame, app, (tab, list), scroll, theme);
    let links = link_spans(body.rows(), &lines);
    app.swarm_mut().set_drawn(drawn, links);
    app.swarm_mut().note_due(Instant::now());
}

/// Use the actual laid-out spans so clipping, code alignment and wide names
/// have the same columns for painting and pointing. The first span of each
/// item line is its inset and tree guides, not part of the link.
fn link_spans(area: Rect, lines: &[ratatui::text::Line<'_>]) -> Vec<Rect> {
    use unicode_width::UnicodeWidthStr;
    let mut links = Vec::new();
    for (y, line) in (area.y..area.bottom()).zip(lines) {
        let mut x = area.x;
        for (i, span) in line.spans.iter().enumerate() {
            let cells = |width| u16::try_from(width).unwrap_or(u16::MAX);
            let content = span.content.as_ref();
            if i != 0 && !content.trim().is_empty() {
                let left = x.saturating_add(cells(content.width() - content.trim_start().width()));
                let right = x
                    .saturating_add(cells(content.trim_end().width()))
                    .min(area.right());
                if left < right {
                    links.push(Rect::new(left, y, right - left, 1));
                }
            }
            x = x.saturating_add(cells(span.width()));
        }
    }
    links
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

/// The list rows on screen in `rows` from row `first`, and where each was
/// drawn with its index among the tab's rows.
fn rows_on_screen(
    app: &App,
    (rows, first): (Rect, usize),
    theme: &Theme,
) -> (Vec<ListRow>, Vec<(Rect, usize)>) {
    let swarm = app.swarm().rows();
    let depths: Vec<usize> = swarm.iter().map(|row| depth_of(app, *row)).collect();
    let look = node::Look::new(app, &depths);
    let (mut lines, mut drawn) = (Vec::new(), Vec::new());
    let mut y = rows.y;
    for (at, row) in swarm.iter().enumerate().skip(first) {
        let left = rows.bottom().saturating_sub(y);
        if left == 0 {
            break;
        }
        let hovered = app.hover() == Some(HoverTarget::SwarmRow(at));
        let state = CellState::of(false, hovered);
        let Some(list_row) = list_row(app, (*row, at), (state, &look), theme) else {
            continue;
        };
        let height = u16::try_from(row.span()).unwrap_or(1).min(left);
        drawn.push((Rect { y, height, ..rows }, at));
        y = y.saturating_add(height);
        lines.push(list_row);
    }
    (lines, drawn)
}

/// The list row of `row`, the tab's row `at`.
fn list_row(
    app: &App,
    (row, at): (SwarmRow, usize),
    (state, look): (CellState, &node::Look<'_>),
    theme: &Theme,
) -> Option<ListRow> {
    let tree = app.swarm().tree();
    Some(match row {
        SwarmRow::Channel => ListRow::Item(node::channel_item(app, state, theme)?),
        SwarmRow::Node(index) => {
            let node = tree.nodes.get(index)?;
            ListRow::Item(look.node_item(app, (node, at), state, theme)?)
        }
        SwarmRow::Archived(index) => {
            let node = tree.archived.get(index)?;
            ListRow::Item(look.node_item(app, (node, at), state, theme)?)
        }
        SwarmRow::Finished { count, parent } => {
            let open = app.swarm().finished_open(parent);
            ListRow::Item(look.finished_item(app, (count, at, open), state, theme))
        }
        SwarmRow::ArchivedHeading { count } => {
            let open = app.swarm().archived_open();
            let hovered = state != CellState::Normal;
            let heading = ListHeading::foldable("Archived", open)
                .with_count(count)
                .with_hover(hovered);
            ListRow::Heading(heading)
        }
    })
}

/// How deep `row` is drawn: a node at its level, a finished group under
/// its parent, the rest at the top.
fn depth_of(app: &App, row: SwarmRow) -> usize {
    let tree = app.swarm().tree();
    let level = |node: usize| tree.nodes.get(node).map_or(0, |node| node.level);
    match row {
        SwarmRow::Node(node) => level(node),
        SwarmRow::Finished {
            parent: Some(parent),
            ..
        } => level(parent) + 1,
        SwarmRow::Channel
        | SwarmRow::Finished { parent: None, .. }
        | SwarmRow::ArchivedHeading { .. }
        | SwarmRow::Archived(_) => 0,
    }
}
