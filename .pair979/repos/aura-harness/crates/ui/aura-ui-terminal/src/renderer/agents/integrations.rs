//! The Integrations app's list: a row per integration, its state's dot in
//! the icon column, then its name where every list's names start, nothing
//! more. A click shows its page, a right click its menu
//! (`app/apps/integrations`). The manifest's glyph is not drawn.
//!
//! ```text
//!  ⌕  Search integrations
//!  ●  GitHub
//!  ○  boxd
//!  ●  Runpod
//! ```
//!
//! The search row on top, with no `+`, keeps the integrations whose name
//! holds what is typed in it. "› Vault" is pinned under the list, its mark the submenu icon, and opens the VAULT screen in its
//! place ([`vault`]).
//!
//! The dot is the shared [`StatusDot`], as MEMBERS and QUEUE draw it:
//! connected `Ok` (success), not connected `Off` (a hollow `○`, muted), failed
//! `Failed` (error), a Connect or Test running `Busy` (warning), and a row
//! whose status is still being checked `Waiting` (a quiet muted `●`). The row
//! under the pointer, and the row whose menu is open, are lit; the row
//! whose page the main panel shows is selected, as the open channel is.

mod vault;

use super::{row_icon, search_row, split_search};
use crate::app::list_search::SearchList;
use crate::app::{AgentsTab, HoverTarget, MenuTarget, PaneTab};
use crate::components::{CellState, StatusDot, StatusIcon};
use crate::events::{IntegrationState, IntegrationView};
use crate::renderer::chrome::Body;
use crate::view::{ListItem, ListRow, ListView};
use crate::{App, Icon, Theme};
use ratatui::{layout::Rect, Frame};

/// The shared dot for `state`, as MEMBERS and QUEUE draw theirs.
pub(crate) const fn state_dot(state: IntegrationState) -> StatusDot {
    match state {
        IntegrationState::Connected => StatusDot::Ok,
        IntegrationState::NotConnected => StatusDot::Off,
        IntegrationState::Failed => StatusDot::Failed,
        IntegrationState::Busy => StatusDot::Busy,
        IntegrationState::Checking => StatusDot::Waiting,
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
    if app.vault_open() {
        vault::render_vault(frame, area, body, app, theme);
        return;
    }
    let split = split_search(app, (area, body), 1, true);
    let (rows, pinned) = (split.rows, split.pinned.unwrap_or_default());
    let visible = usize::from(rows.height);
    let (search, _) = search_row(app, SearchList::Integrations, split.search, None);
    app.set_integration_rows_area(rows);
    app.set_vault_entry_area(pinned);
    let first = app.sync_integrations_scroll(visible);
    let list = ListView {
        search: Some(search),
        ..integrations_list(app, (first, visible), theme)
    };
    let tab = PaneTab::Agents(AgentsTab::Integrations);
    Body::new(area, rows)
        .with_search(split.search)
        .with_pinned(pinned)
        .draw_list(frame, app, (tab, list), theme);
}

/// The integrations from `first`, `visible` of those the search shows;
/// with none, whether they are still loading.
fn integrations_list(app: &App, (first, visible): (usize, usize), theme: &Theme) -> ListView {
    let menu_target = app.context_menu().map(|menu| &menu.target);
    let page = app.integration_page_id();
    let shown = app.shown_integrations();
    let rows = shown
        .iter()
        .skip(first)
        .take(visible)
        .filter_map(|&index| app.integrations().get(index).map(|view| (index, view)))
        .map(|(index, view)| {
            let hovered = app.hover() == Some(HoverTarget::IntegrationRow(index))
                || matches!(menu_target, Some(MenuTarget::Integration(id)) if *id == view.id);
            let picked = page == Some(view.id.as_str());
            ListRow::Item(row_item(view, CellState::of(picked, hovered), theme))
        })
        .collect();
    let total = app.integrations().len();
    let empty = app.integrations_empty_text();
    let vault_hovered = app.hover() == Some(HoverTarget::IntegrationRow(total));
    let vault = ListItem::new(
        CellState::of(false, vault_hovered),
        row_icon(app, Icon::Submenu, theme),
        "Vault",
    );
    ListView {
        rows,
        first,
        total: shown.len().max(1),
        empty: (total == 0).then(|| empty.to_owned()),
        pinned: Some(vault),
        ..ListView::default()
    }
}

/// An integration's item: its state's dot, then its name.
fn row_item(view: &IntegrationView, state: CellState, theme: &Theme) -> ListItem {
    let dot = state_dot(view.state);
    let icon = StatusIcon::new(dot.glyph(), dot.color(theme));
    ListItem::new(state, icon, view.name.clone())
}
