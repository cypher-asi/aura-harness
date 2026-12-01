//! The right column's panel while a channel is open: its MEMBERS and its
//! INFO. QUEUE and TASKS are drawn elsewhere.
//!
//! MEMBERS is the coordinator, then the agents it started, each with the
//! subagents it spawned in a tree below it. Each takes two rows: the permanent agent it is an
//! instance of (`subagent` for a subagent of none), with its code at the
//! right, then what it is doing. While it works that line follows the
//! step (`Read parser.rs`, `Thinking`, `Writing`), and a new step slides
//! up into the row; otherwise it is the title (a subagent's subtask),
//! else `Working…` or `Idle`. A member has the `@` that marks a
//! permanent agent on AGENTS in its icon column, and a subagent the line
//! from the member that spawned it; either shows the spinner there while
//! it works. A member that runs in the cloud has the `☁` PROJECTS shows
//! after its name, with its owner's name when it is another user's; one
//! in plan mode, such as a member planning its task, has PROJECTS' `(P)`
//! there instead. ACTIVE heads them and ARCHIVED lists the members
//! archived once their task was done; a click on either chevron folds that section (see `channel_archive`).
//!
//! INFO is what the channel is, as an info document: its slug, title
//! and description, who coordinates it, how many members it has, the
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

use super::agents::projects::{spawn_guides, status_guides};
use super::agents::{agent_badge, agent_cloud, working_icon, FAILED_ICON};
use super::channel_archive;
use super::chrome::{Body, ScrollView};
use super::modals::placement_name;
use super::side_list::render_empty;
use super::text::display_width;
use crate::animation::AURA_WIDTH;
use crate::app::{AgentRowEnd, HoverTarget, MemberLine, Pane, CHANNEL_MEMBER_ROWS};
use crate::components::{
    cell_style, detail_row, tree_row, CellState, Info, InfoDoc, StatusIcon, Value, ROW_INSET,
};
use crate::events::{AgentSummary, ChannelSummary};
use crate::host::PlacementView;
use crate::{App, PaneTab, SidePanelTab, Theme};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::Line,
    Frame,
};
/// What a member's second row says while it works with no title.
const WORKING: &str = "Working…";
/// What a member's second row says while it waits with no title.
const IDLE: &str = "Idle";

/// What a member starting on its cloud machine is doing.
pub(super) const STARTING: &str = "Starting in the cloud…";

/// What a member whose turn waits for the one already under way on its
/// machine is doing.
const WAITING: &str = "Waiting for its machine…";

/// What a member whose running cloud turn Aura reconnects to is doing.
const RECONNECTING: &str = "Reconnecting…";

/// Before why a member's work failed.
const FAILED: &str = "Failed";

/// What a member's second row says while the model refused its sign-in
/// and it waits, its work kept, for one that works.
pub(super) const WAITING_FOR_SIGN_IN: &str = "Waiting for sign-in";

/// Draw the open channel's members into `inner`, the body below the tab
/// bar of the panel bordered by `area`. Without an open channel there is
/// nothing to draw.
pub(super) fn render_channel_members(
    frame: &mut Frame,
    area: Rect,
    inner: Rect,
    app: &mut App,
    theme: &Theme,
) {
    let Some(channel) = app.open_channel().cloned() else {
        return;
    };
    if channel.members.is_empty() {
        render_empty(frame, inner, "No members yet.", theme);
        return;
    }
    let body = Body::items(app, (area, inner), CHANNEL_MEMBER_ROWS);
    let visible = body.visible();
    app.set_channel_member_rows_area(body.rows());
    // A panel too short for one member's two rows still shows its name.
    let first = app.sync_channel_members_scroll((visible / CHANNEL_MEMBER_ROWS).max(1));
    let width = body.width();
    let code_width = channel_archive::code_width(app, &channel);
    let shown = app.shown_channel_members();
    let lines = member_lines(
        app,
        (&channel, (width, code_width)),
        (&shown, (first, visible)),
        (body.rows(), theme),
    );
    let view = ScrollView {
        total: shown.len() * CHANNEL_MEMBER_ROWS,
        visible,
        first: first * CHANNEL_MEMBER_ROWS,
    };
    body.draw(frame, lines, view, theme);
}

/// The rows of MEMBERS on screen, from shown index `first`, at most
/// `visible` of them.
fn member_lines<'a>(
    app: &mut App,
    (channel, (width, code_width)): (&ChannelSummary, (usize, usize)),
    (shown, (first, visible)): (&[usize], (usize, usize)),
    (origin, theme): (Rect, &Theme),
) -> Vec<Line<'a>> {
    let mut y = origin.y;
    let mut lines = Vec::new();
    for &index in shown.iter().skip(first) {
        if lines.len() >= visible {
            break;
        }
        if index == app.channel_active_header() {
            y = channel_archive::push_section(
                &mut lines,
                channel_archive::active_rows(app, theme),
                visible,
                y,
            );
            continue;
        }
        let archived = channel_archive::rows(app, channel, (width, code_width), index, theme);
        if let Some(rows) = archived {
            y = channel_archive::push_section(&mut lines, rows, visible, y);
            continue;
        }
        let drawn = member_rows(app, (width, code_width), &channel.members, index, theme);
        lines.push(drawn.lines[0].clone());
        y = y.saturating_add(1);
        if lines.len() >= visible {
            break;
        }
        app.note_member_status(
            &drawn.agent,
            &drawn.said,
            theme.animate_spinners,
            (y, usize::from(origin.x) + drawn.lead, drawn.room),
        );
        lines.push(drawn.lines[1].clone());
        y = y.saturating_add(1);
    }
    lines
}

/// One member's two rows, who it is, and what its second row says and
/// where.
struct MemberDrawn<'a> {
    lines: [Line<'a>; CHANNEL_MEMBER_ROWS],
    agent: String,
    said: MemberLine,
    /// Columns from the row's left to the status text
    lead: usize,
    /// Columns the status text may cover
    room: usize,
}

/// Member `index` of `members`, on two rows: the permanent agent it is an
/// instance of, under the guides from the agent that spawned it, after
/// its icon ([`member_icon`]), and its plan mode ([`agent_badge`]), with
/// its cloud ([`agent_cloud`]) and its code at the right, the code in a
/// column `code_width` wide; then, in gray, what it works on. Lit when it
/// is the agent in the chat, or the folded member that agent is hidden
/// under.
fn member_rows<'a>(
    app: &App,
    (width, code_width): (usize, usize),
    members: &[AgentSummary],
    index: usize,
    theme: &Theme,
) -> MemberDrawn<'a> {
    let member = &members[index];
    let selected = members
        .iter()
        .position(|member| member.id == app.active_agent_id())
        .is_some_and(|active| app.shown_channel_member_of(active) == index);
    let hovered = app.hover() == Some(HoverTarget::ChannelMemberRow(index));
    let state = CellState::of(selected, hovered);
    let name = if member.depth == 0 {
        theme.colors.list_primary
    } else {
        theme.colors.muted
    };
    let cell = cell_style(theme, state, Style::default().fg(name));
    let guides = spawn_guides(members, index);
    let mark = super::agents::cloud_mark(app, member);
    let cloud = agent_cloud(theme, app.cloud_agent_active(member), mark.as_ref());
    let end = AgentRowEnd::definition(width, (member_code(app, member), code_width))
        .with_cloud(cloud.is_some());
    let name_row = tree_row(
        width,
        (&guides, theme.colors.faint),
        member_icon(app, (member, index), theme),
        (
            member_name(member),
            agent_badge(theme, member.plan_mode, mark.as_ref()),
        ),
        cell,
        (&end, cloud),
        &[],
    );
    let (said, color) = member_status(app, member, theme);
    let detail = status_guides(&guides);
    let (lead, room) = status_room(&detail, width);
    let status = cell_style(theme, state, Style::default().fg(color));
    let status_row = detail_row(width, &detail, &said.text, (status.bg, status.text), theme);
    MemberDrawn {
        lines: [name_row, status_row],
        agent: member.id.clone(),
        said,
        lead,
        room,
    }
}

/// Columns from a detail row's left to its text, and how wide that text
/// may be, matching [`detail_row`].
fn status_room(guides: &str, width: usize) -> (usize, usize) {
    let lead = format!("{:ROW_INSET$}{guides}{}", "", " ".repeat(AURA_WIDTH + 1));
    let lead = display_width(&lead);
    (lead, width.saturating_sub(lead + ROW_INSET))
}

/// A member's icon column: the spinner while it, or a subagent folded
/// under it, works; else `▸` over the subagents it folds, `▾` once they
/// show; else the `@` of a member, or nothing for a subagent, whose
/// guides run on through it.
fn member_icon(app: &App, (member, index): (&AgentSummary, usize), theme: &Theme) -> StatusIcon {
    let starting = (member.starting || member.start_step.is_some()) && member.error.is_none();
    if app.agent_thinking(member) || app.channel_member_hides_working(index) || starting {
        working_icon(app, theme)
    } else if member.error.is_some() {
        StatusIcon::new(FAILED_ICON, crate::renderer::failure_color(theme))
    } else if let Some(folded) = app.channel_member_fold(index) {
        StatusIcon::new(if folded { "▸" } else { "▾" }, theme.colors.muted)
    } else if member.depth == 0 {
        StatusIcon::new("@", theme.colors.muted)
    } else {
        StatusIcon::new("", theme.colors.muted)
    }
}

/// What a member's second row warns of while its work goes on: that its
/// calls run on zOS credits after the Claude plan's limit, or that its
/// machine is low on disk.
fn warning_status(member: &AgentSummary) -> Option<String> {
    member
        .plan_fallback
        .clone()
        .or_else(|| member.low_disk.as_deref().map(low_disk_status))
}

/// What a member's first row calls it: the permanent agent it is an
/// instance of, `subagent` for a subagent of none, else its name.
pub(super) fn member_name(member: &AgentSummary) -> &str {
    match member.definition.as_deref() {
        Some(definition) => definition,
        None if member.depth > 0 => "subagent",
        None => &member.name,
    }
}

/// What a member's second row says, and in which color: why its work
/// failed, in red; that it is starting on its cloud machine, that its
/// turn waits for the one already under way there, or that Aura
/// reconnects to the turn running there; else, while it works, the step
/// it is on; else its title, else the subtask it was spawned for, else
/// whether it is working, in gray. Only the step and the title or idle
/// line slide when they change.
fn member_status(app: &App, member: &AgentSummary, theme: &Theme) -> (MemberLine, Color) {
    let fixed = |text: String, color: Color| (MemberLine::fixed(text), color);
    if let Some(why) = &member.error {
        return fixed(
            format!("{FAILED}: {why}"),
            crate::renderer::failure_color(theme),
        );
    }
    if member.starting && !app.agent_thinking(member) {
        return fixed(
            super::member_tooltip::starting_status(member),
            theme.colors.muted,
        );
    }
    if member.waiting_for_sign_in {
        return fixed(WAITING_FOR_SIGN_IN.to_string(), theme.colors.warning);
    }
    if member.waiting {
        return fixed(WAITING.to_string(), theme.colors.muted);
    }
    if member.reconnecting && member.start_step.is_none() {
        return fixed(RECONNECTING.to_string(), theme.colors.muted);
    }
    // A reconnect, or a turn's wake or node update, at a step.
    if let Some(step) = &member.start_step {
        return fixed(super::member_tooltip::step_status(step), theme.colors.muted);
    }
    if let Some(said) = warning_status(member) {
        return fixed(said, theme.colors.warning);
    }
    if let Some((said, color)) = update_failed_line(app, member, theme) {
        return fixed(said, color);
    }
    let said = live_line(app, member).unwrap_or_else(|| resting_line(app, member));
    (said, theme.colors.muted)
}

/// The step a working member is on, from its chat.
fn live_line(app: &App, member: &AgentSummary) -> Option<MemberLine> {
    app.agent_thinking(member)
        .then(|| app.now_line(&member.id))
        .flatten()
}

/// The title or subtask a member rests on, else `Working…` or `Idle`.
fn resting_line(app: &App, member: &AgentSummary) -> MemberLine {
    let said = member
        .title
        .as_deref()
        .or(member.subtitle.as_deref())
        .map(str::trim)
        .filter(|status| !status.is_empty())
        .map_or_else(
            || {
                if app.agent_thinking(member) {
                    WORKING
                } else {
                    IDLE
                }
                .to_string()
            },
            str::to_string,
        );
    MemberLine::resting(said)
}

/// [`update_failed_status`] in red, for a member whose node the hub
/// couldn't update and that isn't working now.
fn update_failed_line(app: &App, member: &AgentSummary, theme: &Theme) -> Option<(String, Color)> {
    let why = member.update_failed.as_deref()?;
    (!app.agent_thinking(member)).then(|| {
        (
            update_failed_status(why),
            crate::renderer::failure_color(theme),
        )
    })
}

/// What a member's second row says while the hub couldn't update its
/// cloud node.
pub(super) fn update_failed_status(why: &str) -> String {
    let why = why.trim().trim_end_matches('.');
    format!("{UPDATE_FAILED}: {why}; tools stay off until it's updated")
}

/// How [`update_failed_status`] starts.
pub(super) const UPDATE_FAILED: &str = "Node not updated";

/// What a member's second row says while its cloud machine is low on
/// disk, `free` ("6.2 GiB free of 98.0 GiB").
pub(super) fn low_disk_status(free: &str) -> String {
    format!("{LOW_DISK}: {free}")
}

/// How [`low_disk_status`] starts.
pub(super) const LOW_DISK: &str = "Low disk";

/// The member's own code (`RE36`), or, for an agent without one, the
/// abbreviation of the permanent agent it is an instance of.
pub(super) fn member_code<'a>(app: &'a App, member: &'a AgentSummary) -> Option<&'a str> {
    if let Some(code) = member.code.as_deref() {
        return Some(code);
    }
    let definition = member.definition.as_deref()?;
    app.definitions()
        .iter()
        .find(|known| known.name == definition)
        .and_then(|known| known.abbreviation.as_deref())
}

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
