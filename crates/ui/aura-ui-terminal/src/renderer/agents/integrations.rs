//! The Integrations app's list: a row per integration, its state's dot in
//! the icon column, then its icon and name, nothing more. What can be done
//! with one is in its menu (`app/apps/integrations.rs`).
//!
//! ```text
//!  ●  ⑂ GitHub
//!  ○  ☁ boxd
//!  ●  ▣ Runpod
//! ```
//!
//! The dot is the shared [`StatusDot`], as MEMBERS and QUEUE draw it:
//! connected `Ok` (success), not connected `Off` (a hollow `○`, muted), failed
//! `Failed` (error), a Connect or Test running `Busy` (warning). Like any
//! list's icon, it takes the selection's text color on the selected row.

use super::draw_list;
use crate::app::{HoverTarget, MenuTarget, PanelFocus};
use crate::components::{cell_style, list_row, CellState, StatusDot, StatusIcon};
use crate::events::{IntegrationState, IntegrationView};
use crate::renderer::chrome::ScrollView;
use crate::renderer::side_list::empty_line;
use crate::{App, Theme};
use ratatui::{layout::Rect, style::Style, text::Line, Frame};

/// The shared dot for `state`, as MEMBERS and QUEUE draw theirs.
pub(crate) const fn state_dot(state: IntegrationState) -> StatusDot {
    match state {
        IntegrationState::Connected => StatusDot::Ok,
        IntegrationState::NotConnected => StatusDot::Off,
        IntegrationState::Failed => StatusDot::Failed,
        IntegrationState::Busy => StatusDot::Busy,
    }
}

/// Draw the list into `body`, the inside of the panel bordered by `area`,
/// recording where its rows went.
pub(super) fn render_integrations(
    frame: &mut Frame,
    area: Rect,
    body: Rect,
    app: &mut App,
    theme: &Theme,
) {
    let rows = app.list_rows(area, body);
    let visible = usize::from(rows.height);
    app.set_integration_rows_area(rows);
    let first = app.sync_integrations_scroll(visible);
    let focused = app.focus() == PanelFocus::Swarm;
    let total = app.integrations().len();
    let lines = if total == 0 {
        let text = if app.integrations_loaded() {
            "No integrations."
        } else {
            "Loading…"
        };
        vec![empty_line(text, rows.width, theme)]
    } else {
        let menu_target = app.context_menu().map(|menu| &menu.target);
        app.integrations()
            .iter()
            .enumerate()
            .skip(first)
            .take(visible)
            .map(|(index, view)| {
                let selected = focused && index == app.selected_integration();
                let hovered = app.hover() == Some(HoverTarget::IntegrationRow(index))
                    || matches!(menu_target, Some(MenuTarget::Integration(id)) if *id == view.id);
                let state = CellState::of(selected, hovered);
                row_line(view, state, usize::from(rows.width), theme)
            })
            .collect()
    };
    let view = ScrollView {
        total: total.max(1),
        visible,
        first,
    };
    draw_list(frame, (area, rows), lines, None, view, theme, focused);
}

/// An integration's row: its state's dot, then its icon and name.
fn row_line(
    view: &IntegrationView,
    state: CellState,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let dot = state_dot(view.state);
    let cell = cell_style(theme, state, Style::default().fg(theme.colors.foreground));
    let name = format!("{} {}", view.icon, view.name);
    list_row(
        width,
        0,
        StatusIcon::new(dot.glyph(), dot.color(theme)),
        &name,
        cell,
        None,
    )
}
