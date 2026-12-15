//! The agents panel: a CHANNELS | PROJECTS | AGENTS | WORKFLOWS header
//! bar ending in ARCHIVE's box, INTEGRATIONS' plug and BENCH's wrench,
//! over the list of the app in front and nothing else, one module per
//! app.
//!
//! Every app lays its rows out alike, on the design system's columns
//! (`crate::design`), so names line up from one app to the next (drawn
//! here without the row's inset):
//!
//! ```text
//! ⌕  Search …                   +
//! 🗁  WEBSITE                    +
//! ▾  name  detail               5m
//!    ├── name                   2m
//!    └── name                   2d
//! ```
//!
//! - The row's inset (`ROW_INSET`), the icon column (`ICON_COLUMNS`), a
//!   space (`ICON_GAP`), then the name at `NAME_COLUMN`.
//! - The icon column holds one thing: the spinner while the row, or a row
//!   folded under it, works; else the fold chevron over the rows it folds
//!   (`Icon::FoldClosed`, `Icon::FoldOpen`); else the app's mark (`#`,
//!   `@`, a folder, `+`); else nothing. An icon there is an `IconView`
//!   Small in the icon gray ([`row_icon`]).
//! - A muted detail may follow the name, and is cut first. The right end
//!   is muted too: how long ago, a code, or a button: a project's `+`,
//!   an agent's archive button under the pointer, each a small `Button`.
//! - Rows under a row hang from its name on tree lines.
//! - A header grouping rows is in the secondary gray, in capitals, its
//!   label at the name column: a day is a `ListHeading`, and a project an
//!   item whose name is a heading's ([`crate::view::ListItem::heading`]), so it keeps
//!   its folder, fold and drag.
//! - Every tab's first row is its search row ([`split_search`],
//!   [`search_row`]), the shared `SearchField`: what is typed filters
//!   the list under it, and its `+`, for a list that makes something
//!   new, does what the list's "+ New …" row did. While keys go to it,
//!   the cursor stands at its caret ([`place_search_cursor`]).

mod archive;
mod bench;
pub(super) mod channels;
mod drop_marks;
mod integrations;
mod workflows;

pub(super) use workflows::{ignition_text, last_run_text, next_run_text, nodes_text};
pub(super) mod projects;
pub(super) mod roster;

use super::chrome::render_body_block;
use super::header::{self, PanelHeader};
use super::tabs::{IconTab, Tabs};
use crate::app::list_search::SearchList;
use crate::components::{IconView, RowBadge, RowCloud, SearchField, StatusIcon, PLAN_BADGE};
use crate::design::{self, IconSize};
use crate::events::InstancePlace;
use crate::{
    app::{AgentsTab, HoverTarget, Pane},
    host::PlacementView,
    App, Icon, Theme,
};
use ratatui::{
    layout::{Position, Rect},
    Frame,
};

/// Render the agents panel: a CHANNELS | PROJECTS | AGENTS | WORKFLOWS
/// header bar ending in the icon tabs, over the shown tab's list alone:
/// the channels, the live agents, the roster of permanent agents, the
/// workflows, the integrations, the benchmarks or the archived agents.
/// The body holds no heading for any other tab; the bar is the only way
/// to them.
pub(super) fn render_agents_panel(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let panel = area;
    let (bar, area) = header::split(area, app.host_chrome());
    let header = agents_header(app, bar);
    header::show(frame, app, (Pane::Agents, panel, bar), &header, theme);

    let Some(body) = render_body_block(frame, area, header.hosted, theme) else {
        return;
    };
    match app.agents_tab() {
        AgentsTab::Channels => channels::render_channels(frame, area, body, app, theme),
        AgentsTab::Projects => projects::render_projects(frame, area, body, app, theme),
        AgentsTab::Roster => roster::render_roster(frame, area, body, app, theme),
        AgentsTab::Bench => bench::render_bench(frame, area, body, app, theme),
        AgentsTab::Archive => archive::render_archive(frame, area, body, app, theme),
        AgentsTab::Integrations => {
            integrations::render_integrations(frame, area, body, app, theme);
        }
        AgentsTab::Workflows => workflows::render_workflows(frame, area, body, app, theme),
    }
}

/// The agents panel's header in `bar`: the labelled tabs, then the icon
/// tabs, ARCHIVE's box, INTEGRATIONS' plug and BENCH's wrench, each in a
/// cell of its own at the right end. Where they fell is recorded for the
/// pointer.
fn agents_header(app: &mut App, bar: Rect) -> PanelHeader<'static, AgentsTab> {
    let hosted = app.host_chrome();
    let glyph = |tab: AgentsTab| tab.icon().map(|icon| app.icon(icon));
    let [leads @ .., last] = AgentsTab::ICON_TABS;
    let lead_glyphs: Vec<&str> = leads.iter().filter_map(|&tab| glyph(tab)).collect();
    let last_glyph = glyph(last);
    let end = header::bar_end(
        bar,
        &lead_glyphs,
        (last_glyph, false, false),
        AgentsTab::layout,
    );
    let cells = icon_cells(&end);
    let icon_tabs: Vec<IconTab<AgentsTab>> = AgentsTab::ICON_TABS
        .into_iter()
        .zip(cells)
        .filter_map(|(tab, cell)| glyph(tab).map(|icon| IconTab { tab, icon, cell }))
        .collect();
    if !hosted {
        app.set_agent_tabs_area(Rect {
            width: end.tabs,
            ..bar
        });
        app.set_agent_icon_areas(cells);
    }
    let hovered = match app.hover() {
        Some(HoverTarget::AgentTab(tab)) => Some(tab),
        _ => None,
    };
    let (lead_icons, icon_tab) = match icon_tabs.split_last() {
        Some((&last, leads)) => (leads.to_vec(), Some(last)),
        None => (Vec::new(), None),
    };
    PanelHeader {
        tabs: Tabs {
            lead_icons,
            icon_tab,
            ..Tabs::new(AgentsTab::layout(end.tabs), Some(app.agents_tab()), hovered)
        },
        title: None,
        info: None,
        close: None,
        expand: None,
        scope: None,
        hosted,
    }
}

/// Where each of [`AgentsTab::ICON_TABS`] fell at the bar's end, in its
/// order: the leads, then the last icon's cell; `None` for one not drawn.
fn icon_cells(end: &header::BarEnd) -> [Option<Rect>; AgentsTab::ICON_TABS.len()] {
    let mut cells = [None; AgentsTab::ICON_TABS.len()];
    for (slot, &cell) in cells.iter_mut().zip(&end.leads) {
        *slot = Some(cell);
    }
    if let Some(slot) = cells.last_mut() {
        *slot = end.icon;
    }
    cells
}

/// Where a tab with a search row draws, in its body.
#[derive(Debug, Clone, Copy)]
pub(super) struct Searched {
    /// The search row, the body's first
    pub(super) search: Rect,
    /// The list's rows under it
    pub(super) rows: Rect,
    /// The body's bottom row, for a list that pins an item there
    pub(super) pinned: Option<Rect>,
}

/// `body`, inside the panel bordered by `area`, split into the search
/// row on top, the list's rows under it, and, when `pinned`, the row at
/// the bottom a list pins an item to (INTEGRATIONS' "› Vault"). The rows
/// are cut to the whole items of `item_rows` rows that fit at the list
/// pitch, the search row leading their band, drawn a single-line row
/// tall as a heading is (see [`App::list_items_headed`]).
fn split_search(
    app: &mut App,
    (area, body): (Rect, Rect),
    item_rows: usize,
    pinned: bool,
) -> Searched {
    let bottom = u16::from(pinned).min(body.height);
    let room = Rect {
        height: body.height - bottom,
        ..body
    };
    let pinned = pinned.then_some(Rect {
        y: room.bottom(),
        height: bottom,
        ..body
    });
    let search = Rect {
        height: room.height.min(1),
        ..room
    };
    let item_rows = u16::try_from(item_rows).unwrap_or(1);
    let rows = app.list_items_headed(area, room, item_rows);
    Searched {
        search,
        rows,
        pinned,
    }
}

/// `list`'s search row on `search`, ending in its `+` (lit when
/// `add` holds `true`) for a list that makes something new, and where
/// the `+` went: the area the list's "new" row is hit-tested in, empty
/// without one. Where the row went is recorded for the pointer.
fn search_row(
    app: &mut App,
    list: SearchList,
    search: Rect,
    add: Option<bool>,
) -> (SearchField, Rect) {
    let mut field = app.search_field(list).with_icons(app.host_icons());
    if let Some(hovered) = add {
        field = field.with_add(hovered);
    }
    let caret = field
        .caret_column(usize::from(search.width))
        .and_then(|column| u16::try_from(column).ok())
        .and_then(|column| search.x.checked_add(column))
        .map(|x| Position::new(x, search.y));
    app.set_search_area(search, caret);
    record_search_text(app, list, &field, search);
    let plus = field
        .button_columns(usize::from(search.width))
        .and_then(|columns| {
            let x = search.x.checked_add(u16::try_from(columns.start).ok()?)?;
            let width = u16::try_from(columns.len()).ok()?;
            Some(Rect { x, width, ..search })
        })
        .unwrap_or_default();
    (field, plus)
}

/// Record where `field`, `list`'s search row drawn on `search`, set its
/// text, for the pointer.
fn record_search_text(app: &mut App, list: SearchList, field: &SearchField, search: Rect) {
    let width = usize::from(search.width);
    let room = field.text_room(width);
    let (Ok(name), Ok(room)) = (
        u16::try_from(crate::design::NAME_COLUMN),
        u16::try_from(room),
    ) else {
        return;
    };
    if name >= search.width {
        return;
    }
    app.record_text_field(crate::app::FieldCells {
        id: crate::app::FieldId::Search(list),
        x: search.x + name,
        y: search.y,
        room,
        start: field.shown(width).start,
    });
}

/// Put the cursor at the search row's caret while keys go to the search,
/// as the input box puts it at its own, so it blinks as that one does: a
/// terminal blinks its cursor, the desktop paints it as its caret. A
/// modal hides it, as it hides the input's.
pub(super) fn place_search_cursor(frame: &mut Frame, app: &App) {
    if app.modal().is_some() {
        return;
    }
    if let Some(at) = app.search_caret_cell() {
        frame.set_cursor_position(at);
    }
}

/// What follows an agent's name in every list it is in: `(P)` while it
/// is in plan mode, then, for another user's cloud agent, its owner,
/// dim. The cloud itself has a column of its own ([`agent_cloud`]).
pub(super) fn agent_badge<'b>(
    theme: &Theme,
    plan_mode: bool,
    cloud: Option<&'b CloudMark>,
) -> Option<RowBadge<'b>> {
    let colors = &theme.colors;
    let owner = cloud
        .and_then(|mark| mark.owner.as_deref())
        .map(|owner| (owner, colors.faint));
    if plan_mode {
        return Some(RowBadge {
            then: owner,
            ..RowBadge::new(PLAN_BADGE, colors.success)
        });
    }
    owner.map(|(text, color)| RowBadge::new(text, color))
}

/// The cloud of an agent's row when it runs in the cloud, for the column
/// every cloud in a list shares. It is in the accent while the agent is
/// `active` ([`App::cloud_agent_active`]) and gray otherwise; another
/// user's agent's cloud is dimmer whatever it does. It shows whatever the
/// agent is doing: a cloud member plans first, and its `(P)` must not hide
/// where it runs.
pub(in crate::renderer) fn agent_cloud<'b>(
    theme: &Theme,
    active: bool,
    cloud: Option<&'b CloudMark>,
) -> Option<RowCloud<'b>> {
    let colors = &theme.colors;
    cloud.map(|mark| {
        let color = match (mark.update_failed, mark.owner.is_some(), active) {
            // Its node is older than the hub's, and couldn't be updated.
            (true, _, _) => crate::renderer::failure_color(theme),
            // Its machine is low on disk.
            _ if mark.low_disk => colors.warning,
            (false, true, _) => colors.faint,
            (false, false, true) => colors.success,
            (false, false, false) => colors.muted,
        };
        RowCloud {
            text: &mark.text,
            color,
        }
    })
}

/// A cloud agent's marks: its cloud, then `!` while the hub couldn't
/// update its node, and its owner (`  alice`) when another user's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::renderer) struct CloudMark {
    text: String,
    owner: Option<String>,
    update_failed: bool,
    low_disk: bool,
}

/// [`CloudMark`] of `agent`, when it runs in the cloud. A programmed
/// agent's row (a merge runner's) runs where its instance does.
pub(in crate::renderer) fn cloud_mark(
    app: &App,
    agent: &crate::events::AgentSummary,
) -> Option<CloudMark> {
    if agent.system.is_some() {
        let instance = app.programmed_instance(agent.code.as_deref()?)?;
        return matches!(instance.place, InstancePlace::Cloud { .. }).then(|| CloudMark {
            text: PlacementView::Cloud.mark(app.host_icons()),
            owner: None,
            update_failed: false,
            low_disk: false,
        });
    }
    let owner = app.cloud_owner(&agent.id)?;
    let update_failed = agent.update_failed.is_some();
    let mut text = PlacementView::Cloud.mark(app.host_icons());
    if update_failed {
        text.push_str(UPDATE_FAILED_MARK);
    }
    Some(CloudMark {
        text,
        owner: owner.map(|owner| format!("  {owner}")),
        update_failed,
        // Unshipped work at risk warns in the same colour as a low disk.
        low_disk: agent.low_disk.is_some() || agent.work_at_risk.is_some(),
    })
}

/// What follows a cloud agent's cloud while the hub couldn't update its
/// node, in the failure color with it.
pub(in crate::renderer) const UPDATE_FAILED_MARK: &str = "!";

pub(super) fn aura_icon(app: &App, theme: &Theme) -> StatusIcon {
    StatusIcon::new(&app.aura_frame(), theme.colors.success)
}

/// The braille spinner the chat shows beside work in flight, for a
/// working agent or folded project in the projects list. `key` names the
/// item (an agent's or channel's id, a project's name) and sets where in
/// its lap the spinner is, so a column of busy items doesn't turn in step.
pub(super) fn working_icon(app: &App, key: &str, theme: &Theme) -> StatusIcon {
    StatusIcon::new(app.spinner_char_for(key), theme.colors.muted)
}

/// `icon` in a row's icon column: the design system's small icon, two
/// columns, in the icon gray. A selected row draws it in the selection's
/// color, as it does any icon.
pub(in crate::renderer) fn row_icon(app: &App, icon: Icon, theme: &Theme) -> StatusIcon {
    let view = IconView::new(icon, IconSize::Small, design::icon_color(theme));
    StatusIcon::new(&view.text(app.host_icons()), view.color)
}

/// A mark that is not one of the icons, such as the vault audit's `‹`,
/// in the icon column in the icon gray, as [`row_icon`] draws an icon.
pub(in crate::renderer) fn row_mark(mark: &str, theme: &Theme) -> StatusIcon {
    StatusIcon::new(mark, design::icon_color(theme))
}

/// The fold chevron of a row over rows it folds: open or folded, the
/// chevron a heading has, in the row's icon column.
pub(in crate::renderer) fn fold_icon(app: &App, open: bool, theme: &Theme) -> StatusIcon {
    let icon = if open {
        Icon::FoldOpen
    } else {
        Icon::FoldClosed
    };
    row_icon(app, icon, theme)
}
