//! A channel's INFO: what the channel is, as an info document. Its slug,
//! title and description, who coordinates it, how many members it has, the
//! project its agents work in and where the members it starts run. Every
//! part, the channel itself included, is a section header with its
//! details on indented lines under it, and nothing is bold. A right click
//! anywhere in it opens the channel's menu, whose "Edit channel…"
//! changes the project and where agents run.
//!
//! ```text
//! CHANNEL
//!   #zode
//!   Zode release
//!   Ship the zode crate and its docs.
//!
//! COORDINATOR
//!   Coordinator  CO
//!
//! MEMBERS  2 agents
//!
//! PROJECT
//!   Zode  ~/code/zode
//!
//! AGENTS RUN
//!   In the cloud
//! ```
//!
//! Without a project, PROJECT says so, wrapped to the column:
//!
//! ```text
//! PROJECT
//!   No project — agents work in the channel's folder
//! ```

use super::channel_side::member_code;
use super::chrome::Body;
use super::modals::placement_name;
use crate::app::Pane;
use crate::components::{Info, InfoDoc, Value};
use crate::events::ChannelSummary;
use crate::host::PlacementView;
use crate::{App, PaneTab, SidePanelTab, Theme};
use ratatui::{layout::Rect, text::Line, Frame};

/// Draw what the open channel is into `inner`, the body below the tab bar
/// of the panel bordered by `area`. Without an open channel there is
/// nothing to draw.
pub(super) fn render_channel_info(
    frame: &mut Frame,
    area: Rect,
    inner: Rect,
    app: &mut App,
    theme: &Theme,
) {
    let Some(channel) = app.open_channel() else {
        return;
    };
    let body = Body::new(area, inner);
    let (lines, doc) = info_doc(app, channel, body.text_width(), theme);
    let first = app.sync_channel_info_scroll(lines.len(), body.visible());
    app.set_document_rows(Pane::Side, body.rows(), first);
    let tab = PaneTab::Side(SidePanelTab::ChannelInfo);
    body.draw_doc(frame, app, (tab, first), (lines, doc), theme);
}

/// The INFO tab's lines, `width` columns wide, and the document they are.
fn info_doc(
    app: &App,
    channel: &ChannelSummary,
    width: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, InfoDoc) {
    let mut info = Info::new(width, theme).side_panel();
    // The top reads like every section under it: a header, then the
    // details indented under it.
    info.section("CHANNEL", None);
    info.item(&format!("#{}", channel.slug), None);
    if !channel.title.trim().is_empty() {
        info.text(&channel.title, Value::Plain);
    }
    if !channel.description.trim().is_empty() {
        info.text(&channel.description, Value::Quiet);
    }

    info.section("COORDINATOR", None);
    match channel
        .members
        .iter()
        .find(|member| member.id == channel.coordinator_id)
    {
        Some(coordinator) => info.item(&coordinator.name, member_code(app, coordinator)),
        None => info.text("Not listed", Value::Quiet),
    }

    let count = channel.members.len();
    let unit = if count == 1 { "agent" } else { "agents" };
    info.section("MEMBERS", Some(&format!("{count} {unit}")));

    info.section("PROJECT", None);
    match &channel.project {
        // A project the app no longer lists comes without a folder.
        Some(project) => info.item(
            &project.name,
            Some(project.folder.as_str()).filter(|folder| !folder.is_empty()),
        ),
        None => info.text(NO_PROJECT, Value::Quiet),
    }
    placement_section(&mut info, channel);
    info.into_parts()
}

/// The AGENTS RUN section: where the members the channel starts run. A
/// cloud channel without a project it can use (none, or one the app no
/// longer lists, which comes without a folder) starts them locally.
fn placement_section(info: &mut Info<'_>, channel: &ChannelSummary) {
    info.section("AGENTS RUN", None);
    info.item(placement_name(channel.placement), None);
    let usable_project = channel
        .project
        .as_ref()
        .is_some_and(|project| !project.folder.is_empty());
    if channel.placement == PlacementView::Cloud && !usable_project {
        info.text(CLOUD_WITHOUT_PROJECT, Value::Quiet);
    }
}

/// What INFO says of a cloud channel without a project it can use.
const CLOUD_WITHOUT_PROJECT: &str = "Without a project new members run locally";

/// What INFO says of a channel without a project.
const NO_PROJECT: &str = "No project — agents work in the channel's folder";
