//! The agents panel's AGENTS tab: the search row, whose `+` makes a new
//! permanent agent, over the roster of permanent agents whose name holds
//! what is typed in it.

use super::{search_row, split_search};
use crate::app::list_search::SearchList;
use crate::app::{AgentsTab, HoverTarget, MenuTarget, PaneTab};
use crate::components::{CellState, StatusIcon};
use crate::renderer::chrome::Body;
use crate::renderer::text::display_width;
use crate::view::{ListItem, ListRow, ListView, RowEnd};
use crate::{App, Theme};
use ratatui::{layout::Rect, Frame};

/// Draw the AGENTS tab into `body`, the inside of the panel bordered by
/// `area`, its search row on top.
pub(super) fn render_roster(
    frame: &mut Frame,
    area: Rect,
    body: Rect,
    app: &mut App,
    theme: &Theme,
) {
    let split = split_search(app, (area, body), 1, false);
    let rows = split.rows;
    let visible = usize::from(rows.height);
    let add = app.hover() == Some(HoverTarget::DefinitionRow(app.definitions().len()));
    let (search, plus) = search_row(app, SearchList::Roster, split.search, Some(add));
    app.set_definition_rows_area(rows);
    app.set_new_agent_area(plus);
    app.sync_definitions_scroll(visible);
    let list = ListView {
        search: Some(search),
        ..roster_list(app, (app.definitions_scroll(), visible), theme)
    };
    let tab = PaneTab::Agents(AgentsTab::Roster);
    Body::new(area, rows)
        .with_search(split.search)
        .draw_list(frame, app, (tab, list), theme);
}

/// The roster from `first`, `visible` of the agents its search shows: a
/// gray `@`, the name and, at the far right, the muted abbreviation for
/// each permanent agent. Markers and names share columns with the projects
/// list, and abbreviations are laid out as its codes are
/// ([`RowEnd::Code`]): right-aligned in a column as wide as the widest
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
    let shown = app.shown_definitions();
    let rows = shown
        .iter()
        .skip(first)
        .take(visible)
        .filter_map(|&i| definitions.get(i).map(|definition| (i, definition)))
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
    ListView {
        rows,
        first,
        total: shown.len(),
        ..ListView::default()
    }
}
