//! The agents panel's AGENTS tab: the search row, whose `+` makes a new
//! permanent agent, over the roster of permanent agents whose name holds
//! what is typed in it, each programmed agent with its running instances
//! under it (`docs/programmed-agents.md`).

use super::{row_icon, search_row, split_search};
use crate::app::list_search::SearchList;
use crate::app::{AgentsTab, HoverTarget, MenuTarget, PaneTab, RosterRow};
use crate::components::{CellState, StatusDot, StatusIcon};
use crate::events::{
    AgentDefinitionSummary, InstancePlace, InstanceState, ProgrammedAgent, ProgrammedInstance,
};
use crate::host::PlacementView;
use crate::icon::Icon;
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

/// The roster from `first`, `visible` of the rows its search shows: a
/// gray `@`, the name and, at the far right, the muted abbreviation for
/// each permanent agent; a programmed agent has Carbon's settings icon
/// instead of the `@`, and its running instances under it, one row each
/// ([`instance_item`]). Markers and names share columns with the
/// projects list, and abbreviations and codes are laid out as its codes
/// are ([`RowEnd::Code`]): right-aligned in a column as wide as the
/// widest one, one space from the edge, in the time color on the row's
/// fill. A long name is cut first; a row that would leave the name fewer
/// than four columns drops its abbreviation. The row under the pointer,
/// and the row whose menu is open, are lit.
pub(in crate::renderer) fn roster_list(
    app: &App,
    (first, visible): (usize, usize),
    theme: &Theme,
) -> ListView {
    let definitions = app.definitions();
    let instances = app.programmed_instances();
    let codes = definitions.iter().filter_map(|d| d.abbreviation.as_deref());
    let column = codes
        .chain(instances.iter().map(|instance| instance.code.as_str()))
        .map(display_width)
        .max()
        .unwrap_or(0);
    let shown = app.shown_roster_rows();
    let rows = shown
        .iter()
        .skip(first)
        .take(visible)
        .filter_map(|&row| match row {
            RosterRow::Definition(i) => {
                let definition = definitions.get(i)?;
                Some(definition_item(app, (i, definition), column, theme))
            }
            RosterRow::Instance(j) => {
                let instance = instances.get(j)?;
                Some(instance_item(app, (j, instance), column, theme))
            }
        })
        .map(ListRow::Item)
        .collect();
    ListView {
        rows,
        first,
        total: shown.len(),
        ..ListView::default()
    }
}

/// The row of permanent agent `i`, its abbreviation in a column `column`
/// wide.
fn definition_item(
    app: &App,
    (i, definition): (usize, &AgentDefinitionSummary),
    column: usize,
    theme: &Theme,
) -> ListItem {
    let menu_target = app.context_menu().map(|menu| &menu.target);
    let menu =
        matches!(menu_target, Some(MenuTarget::Definition(open)) if *open == definition.name);
    let hovered = app.hover() == Some(HoverTarget::DefinitionRow(i));
    let state = CellState::of(false, hovered || menu);
    let icon = match definition.programmed {
        Some(_) => row_icon(app, Icon::Settings, theme),
        None => StatusIcon::new("@", theme.colors.muted),
    };
    ListItem {
        end: Some(RowEnd::Code {
            code: definition.abbreviation.clone(),
            column,
        }),
        ..ListItem::new(state, icon, definition.name.clone())
    }
}

/// The row of programmed instance `j`, one level in under its agent: its
/// state's dot (running in the success color, idle muted, stuck in red
/// with its name, stopped hollow), what it serves, what it does now (or
/// what is wrong) after its cloud when it runs on a machine of its own,
/// and its code. An instance with nothing to say (a runner only up or
/// starting) shows no detail and no cloud.
fn instance_item(
    app: &App,
    (j, instance): (usize, &ProgrammedInstance),
    column: usize,
    theme: &Theme,
) -> ListItem {
    let menu_target = app.context_menu().map(|menu| &menu.target);
    let menu = matches!(menu_target, Some(MenuTarget::Instance(open)) if *open == instance.code);
    let open = app.instance_panel() == Some(instance.code.as_str())
        || app.runner_panel().is_some_and(|panel| {
            instance.agent == ProgrammedAgent::MergeRunner
                && instance.channels.contains(&panel.channel_id)
        });
    let hovered = app.hover() == Some(HoverTarget::InstanceRow(j));
    let dot = match instance.state {
        InstanceState::Running => StatusDot::Ok,
        InstanceState::Idle => StatusDot::Waiting,
        InstanceState::Stuck => StatusDot::Failed,
        InstanceState::Stopped => StatusDot::Off,
    };
    let icon = StatusIcon::new(dot.glyph(), dot.color(theme));
    let said = instance.error.as_ref().unwrap_or(&instance.title);
    // A one-line row with a detail has no cloud column (that is a tree
    // row's), so a cloud instance's detail starts with the cloud. With
    // nothing said (a runner only up or starting) the row is its dot,
    // name and code alone: a lone cloud is noise.
    let said = said.trim();
    let detail = match &instance.place {
        _ if said.is_empty() => None,
        InstancePlace::Cloud { .. } => {
            let cloud = PlacementView::Cloud.mark(app.host_icons());
            Some(format!("{cloud} {said}"))
        }
        InstancePlace::Local => Some(said.to_string()),
    };
    ListItem {
        depth: 1,
        name_color: (instance.state == InstanceState::Stuck)
            .then(|| crate::renderer::failure_color(theme)),
        detail,
        end: Some(RowEnd::Code {
            code: Some(instance.code.clone()),
            column,
        }),
        ..ListItem::new(
            CellState::of(open, hovered || menu),
            icon,
            instance.label.clone(),
        )
    }
}
