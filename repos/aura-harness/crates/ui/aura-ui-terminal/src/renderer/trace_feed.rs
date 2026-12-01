//! TRACE tab: live feed of recorded steps and harness decisions.

use super::chrome::{Body, ScrollView};
use super::graph::status_glyph;
use super::side_list::{name_style, render_empty, render_hidden, Lit, Tone};
use crate::app::{HoverTarget, MenuTarget};
use crate::components::{cell_style, list_row_with_detail, StatusIcon};
use crate::events::TraceNodeStatus;
use crate::{App, Theme};
use ratatui::{layout::Rect, text::Line, Frame};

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
    let lit = trace_lit(app);
    let width = body.width();
    let feed = app.trace_feed();
    let lines: Vec<Line> = feed
        .entries()
        .enumerate()
        .skip(scroll)
        .take(visible)
        .map(|(i, entry)| {
            let state = lit.state(i, false);
            let tone = Tone::active_if(entry.node.status == TraceNodeStatus::Pending);
            let cell = cell_style(theme, state, name_style(tone, theme));
            let (glyph, color) = status_glyph(entry.node.status, theme);
            let seq = entry.node.seq.map(|seq| format!("#{seq}"));
            list_row_with_detail(
                width,
                0,
                StatusIcon::new(glyph, color),
                (&entry.node.label, Some(&entry.node.detail)),
                cell,
                seq.as_deref(),
            )
        })
        .collect();
    let view = ScrollView {
        total: feed.len(),
        visible,
        first: scroll,
    };
    body.draw(frame, lines, view, theme);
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
