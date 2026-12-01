//! The Integrations app's list: a row per integration, its state's dot in
//! the icon column, then its name where every list's names start, nothing
//! more. What can be done with one is in its menu
//! (`app/apps/integrations.rs`). The manifest's glyph is not drawn.
//!
//! ```text
//!  ●  GitHub
//!  ○  boxd
//!  ●  Runpod
//! ```
//!
//! The dot is the shared [`StatusDot`], as MEMBERS and QUEUE draw it:
//! connected `Ok` (success), not connected `Off` (a hollow `○`, muted), failed
//! `Failed` (error), a Connect or Test running `Busy` (warning). The row
//! under the pointer, and the row whose menu is open, are lit.

use crate::app::{AgentsTab, HoverTarget, MenuTarget, PaneTab};
use crate::components::{CellState, StatusDot, StatusIcon};
use crate::events::{IntegrationState, IntegrationView};
use crate::renderer::chrome::Body;
use crate::view::{ListItem, ListRow, ListView};
use crate::{App, Theme};
use ratatui::{layout::Rect, Frame};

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
    let list = integrations_list(app, (first, visible), theme);
    let tab = PaneTab::Agents(AgentsTab::Integrations);
    Body::new(area, rows).draw_list(frame, app, (tab, list), theme);
}

/// The integrations from `first`, `visible` of them; with none, whether
/// they are still loading.
fn integrations_list(app: &App, (first, visible): (usize, usize), theme: &Theme) -> ListView {
    let menu_target = app.context_menu().map(|menu| &menu.target);
    let rows = app
        .integrations()
        .iter()
        .enumerate()
        .skip(first)
        .take(visible)
        .map(|(index, view)| {
            let hovered = app.hover() == Some(HoverTarget::IntegrationRow(index))
                || matches!(menu_target, Some(MenuTarget::Integration(id)) if *id == view.id);
            ListRow::Item(row_item(view, CellState::of(false, hovered), theme))
        })
        .collect();
    let total = app.integrations().len();
    let empty = if app.integrations_loaded() {
        "No integrations."
    } else {
        "Loading…"
    };
    ListView {
        rows,
        first,
        total: total.max(1),
        empty: (total == 0).then(|| empty.to_owned()),
        ..ListView::default()
    }
}

/// An integration's item: its state's dot, then its name.
fn row_item(view: &IntegrationView, state: CellState, theme: &Theme) -> ListItem {
    let dot = state_dot(view.state);
    let icon = StatusIcon::new(dot.glyph(), dot.color(theme));
    ListItem::new(state, icon, view.name.clone())
}
