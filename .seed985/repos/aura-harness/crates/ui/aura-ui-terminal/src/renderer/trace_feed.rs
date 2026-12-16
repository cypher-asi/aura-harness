//! TRACE tab: live feed of recorded steps and harness decisions.

use super::chrome::Body;
use super::graph::status_glyph;
use super::side_list::{render_empty, render_hidden, Lit};
use crate::app::{HoverTarget, MenuTarget};
use crate::components::StatusIcon;
use crate::view::{ListItem, ListRow, ListView, RowEnd};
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
    let feed = app.trace_feed();
    if feed.is_empty() && feed.hidden() > 0 {
        render_hidden(frame, inner, ("steps", feed.hidden()), theme);
        return;
    }
    if feed.is_empty() {
        render_empty(frame, inner, "No steps yet.", theme);
        return;
    }

    let body = Body::list(app, area, inner);
    let visible = body.visible();
    let scroll = app.sync_trace_scroll(visible);
    app.set_trace_rows_area(body.rows(), scroll);
    let list = trace_list(app, (scroll, visible), theme);
    let tab = PaneTab::Side(SidePanelTab::Trace);
    body.draw_list(frame, app, (tab, list), theme);
}

/// The steps on screen, the `visible` from `first` on.
fn trace_list(app: &App, (first, visible): (usize, usize), theme: &Theme) -> ListView {
    let lit = trace_lit(app);
    let feed = app.trace_feed();
    let rows = feed
        .entries()
        .enumerate()
        .skip(first)
        .take(visible)
        .map(|(i, entry)| {
            let (glyph, color) = status_glyph(entry.node.status, theme);
            let icon = StatusIcon::new(glyph, color);
            ListRow::Item(ListItem {
                detail: Some(entry.node.detail.clone()),
                end: entry.node.seq.map(|seq| RowEnd::Text(format!("#{seq}"))),
                ..ListItem::new(lit.state(i, false), icon, entry.node.label.clone())
            })
        })
        .collect();
    ListView {
        rows,
        first,
        total: feed.len(),
        ..ListView::default()
    }
}

/// The steps the pointer lights: the hovered one, and the selected one
/// while its menu is open.
fn trace_lit(app: &App) -> Lit {
    let hovered = match app.hover() {
        Some(HoverTarget::TraceRow(index)) => Some(index),
        _ => None,
    };
    let menu_open = matches!(
        app.context_menu().map(|menu| &menu.target),
        Some(MenuTarget::Step { .. })
    );
    Lit::new(hovered, (app.trace_feed().selected(), menu_open))
}
