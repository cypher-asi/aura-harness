//! TRACE tab: live feed of recorded steps and harness decisions.

use super::chrome::Body;
use super::graph::status_glyph;
use super::side_list::{render_empty, render_hidden};
use crate::app::{HoverTarget, PanelFocus};
use crate::components::{CellState, StatusIcon};
use crate::view::{ListItem, ListView};
use crate::{App, PaneTab, SidePanelTab, Theme};
use ratatui::{layout::Rect, Frame};

/// Draw the feed into `inner`, the body below the tab bar of the panel
/// bordered by `area`.
pub(super) fn render_trace_feed(
    frame: &mut Frame,
    area: Rect,
    inner: Rect,
    app: &mut App,
    theme: &Theme,
) {
    let is_focused = app.focus() == PanelFocus::Sandbox;
    let feed = app.trace_feed();
    if feed.is_empty() && feed.hidden() > 0 {
        render_hidden(frame, inner, ("steps", feed.hidden()), theme);
        return;
    }
    if feed.is_empty() {
        render_empty(frame, inner, "No steps yet.", theme);
        return;
    }

    let body = Body::list(app, area, inner, is_focused);
    let visible = body.visible();
    let scroll = app.sync_trace_scroll(visible);
    app.set_trace_rows_area(body.rows(), scroll);
    let list = trace_list(app, (scroll, visible), is_focused, theme);
    let tab = PaneTab::Side(SidePanelTab::Trace);
    body.draw_list(frame, app, (tab, list), theme);
}

/// The steps on screen, the `visible` from `first` on: the panel's cursor
/// on one while it is `focused`.
fn trace_list(
    app: &App,
    (first, visible): (usize, usize),
    focused: bool,
    theme: &Theme,
) -> ListView {
    let hovered = match app.hover() {
        Some(HoverTarget::TraceRow(index)) => Some(index),
        _ => None,
    };
    let feed = app.trace_feed();
    let selected = feed.selected();
    let items = feed
        .entries()
        .enumerate()
        .skip(first)
        .take(visible)
        .map(|(i, entry)| {
            let (glyph, color) = status_glyph(entry.node.status, theme);
            ListItem {
                state: CellState::of(focused && i == selected, hovered == Some(i)),
                depth: 0,
                icon: StatusIcon::new(glyph, color),
                name: entry.node.label.clone(),
                detail: Some(entry.node.detail.clone()),
                end: entry.node.seq.map(|seq| format!("#{seq}")),
            }
        })
        .collect();
    ListView {
        items,
        first,
        total: feed.len(),
        note: None,
    }
}
