//! The agents panel: a HOME title bar over a section per list, the open
//! one showing the list of the app in front, one module per app.
//!
//! Every app lays its rows out alike, so names line up from one app to
//! the next (drawn here without the row's inset):
//!
//! ```text
//! TODAY
//! ▾  name  detail                   5m
//!    ├── name                       2m
//!    └── name                       2d
//! +  New …
//! ```
//!
//! - The row's inset, the icon column (as wide as the aura ring), a space,
//!   then the name.
//! - The icon column holds one thing: the spinner while the row, or a row
//!   folded under it, works; else `▸` over the rows it folds, `▾` once
//!   they show; else the app's mark (`#`, `@`, a folder, `+`); else
//!   nothing.
//! - A muted detail may follow the name, and is cut first. The right end
//!   is muted too: how long ago, a code, or a project's `+`.
//! - Rows under a row hang from its name on tree lines.
//! - A header grouping rows, a project or a day, starts in the icon
//!   column and is written in muted capitals.
//! - The row that makes something new is pinned to the bottom.

mod archive;
mod bench;
pub(super) mod channels;
mod drop_marks;
mod integrations;
mod sections;
mod workflows;

pub(super) use workflows::{ignition_text, last_run_text, next_run_text};
pub(super) mod projects;
pub(super) mod roster;

use super::chrome::render_body_block;
use super::header::{self, PanelHeader};
use super::tabs::Tabs;
use crate::components::{RowBadge, RowCloud, StatusIcon, PLAN_BADGE};
use crate::{
    app::{AgentsTab, Pane},
    host::PlacementView,
    App, Theme,
};
use ratatui::{layout::Rect, Frame};

/// Render the agents panel: a HOME title bar over its sections, the
/// channels, the live agents, the roster of permanent agents, the
/// workflows, the integrations, the benchmarks and the archived agents,
/// one open at a time (see [`sections`]).
pub(super) fn render_agents_panel(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let panel = area;
    let (bar, area) = header::split(area, app.host_chrome());
    let header = agents_header(app, bar);
    header::show(frame, app, (Pane::Agents, panel, bar), &header, theme);

    let Some(inner) = render_body_block(frame, area, header.hosted, theme) else {
        return;
    };
    let layout = sections::layout(inner, app.agents_tab());
    sections::render_headings(frame.buffer_mut(), &layout, app, theme);
    let Some(body) = layout.body else {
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

/// The agents panel's header: the Home app's name. Its lists are
/// sections in the body now, not tabs.
fn agents_header(app: &App, bar: Rect) -> PanelHeader<'static, ()> {
    PanelHeader {
        tabs: Tabs::untabbed(bar.width),
        title: Some(header::Title::Name(crate::ShellApp::Home.label())),
        info: None,
        close: None,
        expand: None,
        scope: None,
        hosted: app.host_chrome(),
    }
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

/// The icon of an agent whose work failed, in the Stop button's red.
pub(in crate::renderer) const FAILED_ICON: &str = "!";

/// The braille spinner the chat shows beside work in flight, for a
/// working agent or folded project in the projects list.
pub(super) fn working_icon(app: &App, theme: &Theme) -> StatusIcon {
    StatusIcon::new(app.spinner_char(), theme.colors.muted)
}
