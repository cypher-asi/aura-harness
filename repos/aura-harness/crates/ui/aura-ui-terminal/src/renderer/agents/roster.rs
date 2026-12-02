//! The agents panel's AGENTS tab: the roster of permanent agents, with
//! "+ New agent" pinned to the bottom.

use super::split_pinned;
use crate::app::{AgentsTab, HoverTarget, MenuTarget, PaneTab};
use crate::components::{CellState, StatusIcon};
use crate::renderer::chrome::Body;
use crate::renderer::text::display_width;
use crate::view::{ListItem, ListRow, ListView, RowEnd};
use crate::{App, Icon, Theme};
use ratatui::{layout::Rect, Frame};

/// Draw the AGENTS tab into `body`, the inside of the panel bordered by
/// `area`, with "+ New agent" pinned to its bottom row.
pub(super) fn render_roster(
    frame: &mut Frame,
    area: Rect,
    body: Rect,
    app: &mut App,
    theme: &Theme,
) {
    let (rows, pinned) = split_pinned(app, area, body);
    let visible = usize::from(rows.height);
    app.set_definition_rows_area(rows);
    app.set_new_agent_area(pinned);
    app.sync_definitions_scroll(visible);
    let list = roster_list(app, (app.definitions_scroll(), visible), theme);
    let tab = PaneTab::Agents(AgentsTab::Roster);
    Body::new(area, rows)
        .with_pinned(pinned)
        .draw_list(frame, app, (tab, list), theme);
}

/// The roster from `first`, `visible` of them: a gray `@`, the name and,
/// at the far right, the muted abbreviation for each permanent agent,
/// then "+  New agent", which the panel pins to its bottom row and which
/// has no abbreviation. Markers and names share columns with the projects
/// list, and abbreviations are laid out as its codes are
/// ([`RowEnd::Code`]): left-aligned in a column as wide as the widest
/// one, one space from the edge, in the time color on the row's fill. A
/// long name is cut first; a row that would leave the name fewer than
/// four columns drops its abbreviation. The row under the pointer, and
/// the row whose menu is open, are lit.
pub(in crate::renderer) fn roster_list(
    app: &App,
    (first, visible): (usize, usize),
    theme: &Theme,
) -> ListView {
    let menu_target = app.context_menu().map(|menu| &menu.target);
    let hovered = |row| app.hover() == Some(HoverTarget::DefinitionRow(row));
    let definitions = app.definitions();
    let column = definitions
        .iter()
        .filter_map(|definition| definition.abbreviation.as_deref())
        .map(display_width)
        .max()
        .unwrap_or(0);
    let rows = definitions
        .iter()
        .enumerate()
        .skip(first)
        .take(visible)
        .map(|(i, definition)| {
            let menu = matches!(menu_target, Some(MenuTarget::Definition(open)) if *open == definition.name);
            let state = CellState::of(false, hovered(i) || menu);
            let icon = StatusIcon::new("@", theme.colors.muted);
            ListRow::Item(ListItem {
                end: Some(RowEnd::Code {
                    code: definition.abbreviation.clone(),
                    column,
                }),
                ..ListItem::new(state, icon, definition.name.clone())
            })
        })
        .collect();
    let new_agent = ListItem::new(
        CellState::of(false, hovered(definitions.len())),
        StatusIcon::new(app.icon(Icon::Add), theme.colors.muted),
        "New agent",
    );
    ListView {
        rows,
        first,
        total: definitions.len(),
        pinned: Some(new_agent),
        ..ListView::default()
    }
}
