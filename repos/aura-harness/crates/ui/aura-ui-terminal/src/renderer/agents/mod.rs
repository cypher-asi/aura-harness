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
//! 🗁  WEBSITE                    +
//! ▾  name  detail               5m
//!    ├── name                   2m
//!    └── name                   2d
//! +  New …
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
//!   item whose name is a heading's ([`ListItem::heading`]), so it keeps
//!   its folder, fold and drag.
//! - The row that makes something new is pinned to the bottom
//!   ([`new_row`]).

mod archive;
mod bench;
pub(super) mod channels;
mod drop_marks;
mod integrations;
mod workflows;

pub(super) use workflows::{ignition_text, last_run_text, next_run_text};
pub(super) mod projects;
pub(super) mod roster;

use super::chrome::render_body_block;
use super::header::{self, PanelHeader};
use super::tabs::{IconTab, Tabs};
use crate::components::{CellState, IconView, RowBadge, RowCloud, StatusIcon, PLAN_BADGE};
use crate::design::{self, IconSize};
use crate::view::ListItem;
use crate::{
    app::{AgentsTab, HoverTarget, Pane},
    host::PlacementView,
    App, Icon, Theme,
};
use ratatui::{layout::Rect, Frame};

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
    let end = header::bar_end_led(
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

/// `body`, inside the panel bordered by `area`, split into a list's rows
/// and the row pinned at its bottom, which holds the list's "+ New …".
/// The rows are cut to those that fit at the list pitch (see
/// [`App::list_rows`]); the pinned row keeps the bottom.
fn split_pinned(app: &mut App, area: Rect, body: Rect) -> (Rect, Rect) {
    split_pinned_items(app, area, body, 1)
}

/// [`split_pinned`] for a list whose items take `item_rows` rows each,
/// as BENCH's do: the rows are cut to the whole items that fit (see
/// [`App::list_items`]).
fn split_pinned_items(app: &mut App, area: Rect, body: Rect, item_rows: usize) -> (Rect, Rect) {
    let rows = Rect {
        height: body.height.saturating_sub(1),
        ..body
    };
    let pinned = Rect {
        y: body.y + rows.height,
        height: body.height.min(1),
        ..body
    };
    let item_rows = u16::try_from(item_rows).unwrap_or(1);
    (app.list_items(area, rows, item_rows), pinned)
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

/// [`CloudMark`] of `agent`, when it runs in the cloud.
pub(in crate::renderer) fn cloud_mark(
    app: &App,
    agent: &crate::events::AgentSummary,
) -> Option<CloudMark> {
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
        low_disk: agent.low_disk.is_some(),
    })
}

/// What follows a cloud agent's cloud while the hub couldn't update its
/// node, in the failure color with it.
pub(in crate::renderer) const UPDATE_FAILED_MARK: &str = "!";

pub(super) fn aura_icon(app: &App, theme: &Theme) -> StatusIcon {
    StatusIcon::new(&app.aura_frame(), theme.colors.success)
}

/// The braille spinner the chat shows beside work in flight, for a
/// working agent or folded project in the projects list.
pub(super) fn working_icon(app: &App, theme: &Theme) -> StatusIcon {
    StatusIcon::new(app.spinner_char(), theme.colors.muted)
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

/// `+  New …`, the row pinned under a list that makes something new: the
/// add icon in the icon column ([`row_icon`]), then `label` where every
/// name starts.
pub(super) fn new_row(app: &App, state: CellState, label: &str, theme: &Theme) -> ListItem {
    ListItem::new(state, row_icon(app, Icon::Add, theme), label)
}
