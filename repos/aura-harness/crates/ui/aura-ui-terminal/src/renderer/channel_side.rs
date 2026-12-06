//! The right column's MEMBERS while a channel is open. Its INFO (see
//! `channel_info`), QUEUE (see `channel_queue`) and TASKS are drawn
//! elsewhere, and none of the agent app's other tabs is listed.
//!
//! MEMBERS is the coordinator, then the agents it started, each with the
//! subagents it spawned in a tree below it, drawn as nested agents are
//! under PROJECTS. Each takes two rows: the permanent agent it is an
//! instance of (`subagent` for a subagent of none), with its code at the
//! right, right-aligned so every code ends in one column, then what it is
//! doing. While it works that line follows the
//! step (`Read parser.rs`, `Thinking`, `Writing`), and a new step slides
//! up into the row; a member with a task takes turns between that and
//! its title, 6 s on the step and 3 s on the title, fading each in (see
//! `now_line::rotation`). Otherwise it is the title (a subagent's subtask),
//! else `Working…` or `Idle`. A member has a dot in its icon column, as
//! every agent row of the channel panel does ([`member_dot`]): red once
//! its work failed, else gray; a subagent has the line from the member
//! that spawned it. Either shows the spinner there while it works. A member that runs in the cloud has the `☁` PROJECTS shows
//! after its name, with its owner's name when it is another user's; one
//! in plan mode, such as a member planning its task, has PROJECTS' `(P)`
//! there instead. The channel's system members come last (the merge
//! runner, the supervisor: parts of the app, not agents), each saying
//! how it stands, in red when it can't do its work. ACTIVE heads them and ARCHIVED lists the members
//! archived once their task was done, under the day each was archived;
//! a click on any heading folds that section or day (see
//! `channel_archive`):
//!
//! ```text
//!  ▾  ACTIVE
//!  ●  coordinator               CO
//!     Idle
//!  ▸  ARCHIVED
//! ```

use super::agents::projects::{spawn_guides, status_guides};
use super::agents::{agent_badge, agent_cloud, working_icon};
use super::channel_archive;
use super::chrome::{Body, ScrollView};
use super::side_list::render_empty;
use super::text::display_width;
use crate::animation::AURA_WIDTH;
use crate::app::{
    offset_of, phase, HoverTarget, MemberLine, Phase, Shows, CHANNEL_MEMBER_ROWS, FADE_STEPS,
};
use crate::components::{fold_chevron, CellState, StatusDot, StatusIcon, ROW_INSET};
use crate::events::AgentSummary;
use crate::member_card::{shown_label, shown_title};
use crate::view::{ItemBadge, ItemCloud, ListItem, ListRow, ListView, RowEnd, SecondRow};
use crate::{App, PaneTab, SidePanelTab, Theme};
use ratatui::{layout::Rect, style::Color, Frame};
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
    let Some(empty) = app.open_channel().map(|channel| channel.members.is_empty()) else {
        return;
    };
    if empty {
        render_empty(frame, inner, "No members yet.", theme);
        return;
    }
    let body = Body::items(app, (area, inner), CHANNEL_MEMBER_ROWS);
    // Opening ARCHIVED or a day adds headings under the rows above it,
    // which must not move them (see `ListBand::keeps_pitch`).
    app.keep_list_pitch(body.rows());
    let visible = body.visible();
    app.set_channel_member_rows_area(body.rows());
    // A panel too short for one member's two rows still shows its name.
    let first = app.sync_channel_members_scroll((visible / CHANNEL_MEMBER_ROWS).max(1));
    let shown = app.shown_channel_members();
    let (rows, notes) = rows_on_screen(
        app,
        body.width(),
        (&shown, first, visible),
        (body.rows(), theme),
    );
    for (note, y) in &notes {
        let column = usize::from(body.rows().x) + note.lead;
        let at = (*y, column, note.room);
        app.note_member_status(&note.agent, &note.said, theme.animate_spinners, at);
    }
    let list = ListView {
        rows,
        first,
        total: shown.len(),
        ..ListView::default()
    };
    let lines = |index| app.channel_member_span(index);
    let scroll = ScrollView {
        total: shown.iter().copied().map(lines).sum(),
        visible,
        first: shown.iter().copied().take(first).map(lines).sum(),
    };
    let tab = PaneTab::Side(SidePanelTab::ChannelMembers);
    body.draw_rows(frame, app, (tab, list), scroll, theme);
}

/// The members on screen from `first`, and each one's status row with
/// the screen row it is on, to note once the rows are built. `rows` is
/// where they are drawn, `visible` how many lines fit. Reads the open
/// channel in place: it holds every member, archived ones too.
fn rows_on_screen(
    app: &App,
    width: usize,
    (shown, first, visible): (&[usize], usize, usize),
    (rows, theme): (Rect, &Theme),
) -> (Vec<ListRow>, Vec<(MemberNote, u16)>) {
    let (mut lines, mut notes) = (Vec::new(), Vec::new());
    let Some(channel) = app.open_channel() else {
        return (lines, notes);
    };
    let code_width = channel_archive::code_width(app, channel);
    // Found once, not on every row.
    let lit = app.lit_channel_member();
    let (mut y, mut drawn) = (rows.y, 0);
    for &index in shown.iter().skip(first) {
        if drawn >= visible {
            break;
        }
        if let Some(row) = channel_archive::row(app, channel, code_width, index, theme) {
            // A heading is one row, so the member under it starts on the next.
            let take = app.channel_member_span(index).min(visible - drawn);
            drawn += take;
            y = y.saturating_add(u16::try_from(take).unwrap_or(0));
            lines.push(row);
            continue;
        }
        let at = (index, lit == Some(index));
        let (item, note) = member_item(app, (width, code_width), &channel.members, at, theme);
        drawn += 1;
        y = y.saturating_add(1);
        if drawn < visible {
            notes.push((note, y));
            drawn += 1;
            y = y.saturating_add(1);
        }
        lines.push(ListRow::Item(item));
    }
    (lines, notes)
}

/// What a member's second row says, and where on the row it is drawn, for
/// the line that slides in when it changes.
struct MemberNote {
    agent: String,
    said: MemberLine,
    /// Columns from the row's left to the status text
    lead: usize,
    /// Columns the status text may cover
    room: usize,
}

/// Member `index` of `members`: the permanent agent it is an instance of,
/// under the guides from the agent that spawned it, after its icon
/// ([`member_icon`]) and its plan mode ([`agent_badge`]), with its cloud
/// ([`agent_cloud`]) and its code at the right, the code in a column
/// `code_width` wide; then, under the name, what it works on. Lit when
/// `selected` ([`App::lit_channel_member`]): the programmed row whose
/// panel is open, or the agent in the chat, or the folded member that
/// agent is hidden under. `width` places the sliding status line.
fn member_item(
    app: &App,
    (width, code_width): (usize, usize),
    members: &[AgentSummary],
    (index, selected): (usize, bool),
    theme: &Theme,
) -> (ListItem, MemberNote) {
    let member = &members[index];
    let (hovered, code_hovered, name_hovered) = member_hover(app, index);
    let state = CellState::of(selected, hovered);
    let guides = spawn_guides(members, index);
    let mark = super::agents::cloud_mark(app, member);
    let cloud = agent_cloud(theme, app.cloud_agent_active(member), mark.as_ref());
    let (said, color) = member_status(app, member, theme);
    let fade = status_fade(app, member, &said, theme);
    let detail = status_guides(&guides);
    let (lead, room) = status_room(&detail, width);
    let item = ListItem {
        guides: Some(guides),
        badge: agent_badge(theme, member.plan_mode, mark.as_ref()).map(ItemBadge::from_row),
        end: Some(RowEnd::Code {
            code: member_code(app, member).map(str::to_owned),
            column: code_width,
        }),
        code_underlined: code_hovered,
        name_underlined: name_hovered,
        cloud: cloud.map(|cloud| ItemCloud {
            text: cloud.text.to_owned(),
            color: cloud.color,
        }),
        second: Some(SecondRow {
            guides: detail,
            text: said.text.clone(),
            color,
        }),
        second_fade: fade,
        ..ListItem::new(
            state,
            member_icon(app, (member, index), theme),
            member_name(member),
        )
    };
    let note = MemberNote {
        agent: member.id.clone(),
        said,
        lead,
        room,
    };
    (item, note)
}

/// Whether the pointer is on member `index`'s row, which lights it;
/// whether on its code, which also underlines the code and opens its
/// card (`App::hovered_channel_member_card`); and whether on its name,
/// which underlines the name as the link to its card's modal.
fn member_hover(app: &App, index: usize) -> (bool, bool, bool) {
    match app.hover() {
        Some(HoverTarget::ChannelMemberCode(at)) if at == index => (true, true, false),
        Some(HoverTarget::ChannelMemberName(at)) if at == index => (true, false, true),
        Some(HoverTarget::ChannelMemberRow(at)) if at == index => (true, false, false),
        _ => (false, false, false),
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
/// under it, works; else the red dot of a member whose work failed;
/// else the shared fold chevron ([`fold_chevron`]), closed over the
/// subagents it folds and open once they show; else the
/// dot of a member ([`member_dot`]), or nothing for a subagent, whose
/// guides run on through it.
fn member_icon(app: &App, (member, index): (&AgentSummary, usize), theme: &Theme) -> StatusIcon {
    let starting = (member.starting || member.start_step.is_some()) && member.error.is_none();
    if app.agent_thinking(member) || app.channel_member_hides_working(index) || starting {
        working_icon(app, &member.id, theme)
    } else if member.error.is_some() {
        member_dot(app, member, theme)
    } else if let Some(folded) = app.channel_member_fold(index) {
        fold_chevron(!folded, app.host_icons(), theme)
    } else if member.depth == 0 {
        member_dot(app, member, theme)
    } else {
        StatusIcon::new("", theme.colors.muted)
    }
}

/// The dot every agent row of the channel panel starts with (MEMBERS,
/// its archived members, INFO), as [`StatusDot`] marks how a thing
/// stands: red once its work failed, half-filled while it works or
/// starts, else the neutral gray dot.
pub(super) fn member_dot(app: &App, member: &AgentSummary, theme: &Theme) -> StatusIcon {
    let dot = if member.error.is_some() {
        StatusDot::Failed
    } else if app.agent_thinking(member) || member.starting {
        StatusDot::Busy
    } else {
        StatusDot::Waiting
    };
    StatusIcon::new(dot.glyph(), dot.color(theme))
}

/// What a member's second row warns of while its work goes on: that its
/// unshipped work is at risk, that its calls run on zOS credits after the
/// Claude plan's limit, or that its machine is low on disk.
fn warning_status(member: &AgentSummary) -> Option<String> {
    member
        .work_at_risk
        .as_deref()
        .map(work_at_risk_status)
        .or_else(|| member.plan_fallback.clone())
        .or_else(|| member.low_disk.as_deref().map(low_disk_status))
}

/// What a member's second row says while its unshipped work is at risk,
/// `line` saying how ("work at risk: 2 commit(s), ...").
pub(super) fn work_at_risk_status(line: &str) -> String {
    let rest = line.strip_prefix("work at risk: ").unwrap_or(line);
    format!("{WORK_AT_RISK}: {rest}")
}

/// How [`work_at_risk_status`] starts.
pub(super) const WORK_AT_RISK: &str = "Work at risk";

/// What a member's first row calls it: the permanent agent it is an
/// instance of, `subagent` for a subagent of none, else its name.
pub(super) fn member_name(member: &AgentSummary) -> &str {
    crate::app::channel_member_label(member)
}

/// What a member's second row says, and in which color: why its work
/// failed, in red; that it is starting on its cloud machine, that its
/// turn waits for the one already under way there, or that Aura
/// reconnects to the turn running there; else, while it works, the step
/// it is on, or in its turn its task ([`rotated`]); else its title, else the subtask it was spawned for, else
/// whether it is working, in gray. Only the step and the title or idle
/// line slide when they change.
pub(super) fn member_status(
    app: &App,
    member: &AgentSummary,
    theme: &Theme,
) -> (MemberLine, Color) {
    let fixed = |text: String, color: Color| (MemberLine::fixed(text), color);
    if member.system.is_some() {
        return system_status(member, theme);
    }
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
    if let Some(held) = super::held_status::held_status(member) {
        return fixed(held, theme.colors.warning);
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
    match live_line(app, member) {
        Some(info) => (rotated(app, member, info), theme.colors.muted),
        None => (resting_line(app, member), theme.colors.muted),
    }
}

/// A working member's `info`, or in its turn its task title (see
/// `now_line::rotation`). A member with no task shows its info alone.
fn rotated(app: &App, member: &AgentSummary, info: MemberLine) -> MemberLine {
    let phase = shown_label(member).zip(member_phase(app, member));
    match phase {
        Some((title, phase)) if phase.shows == Shows::Title => MemberLine::title(title),
        _ => info,
    }
}

/// How far a working member's row has faded in since it turned between
/// its step and its task, while it fades: `said` is what it says.
fn status_fade(
    app: &App,
    member: &AgentSummary,
    said: &MemberLine,
    theme: &Theme,
) -> Option<(usize, usize)> {
    let phase = member_phase(app, member).filter(|_| said.is_live())?;
    let fades = theme.animate_spinners && shown_title(member).is_some() && !phase.still();
    fades.then_some((phase.faded, FADE_STEPS))
}

/// Where a member's rotation is, once its row has shown it at work.
fn member_phase(app: &App, member: &AgentSummary) -> Option<Phase> {
    let worked = app.member_worked(&member.id)?;
    Some(phase(worked, offset_of(&member.id)))
}

/// What a system member's second row says: in red why it can't do its
/// work, else how it stands, which slides when it changes.
fn system_status(member: &AgentSummary, theme: &Theme) -> (MemberLine, Color) {
    match &member.error {
        Some(why) => (
            MemberLine::fixed(why.clone()),
            crate::renderer::failure_color(theme),
        ),
        None => (
            MemberLine::resting(member.title.clone().unwrap_or_else(|| IDLE.to_string())),
            theme.colors.muted,
        ),
    }
}

/// The step a working member is on, from its chat.
fn live_line(app: &App, member: &AgentSummary) -> Option<MemberLine> {
    app.agent_thinking(member)
        .then(|| app.now_line(&member.id))
        .flatten()
}

/// The task a member works on or last finished, as its card shows it too
/// (`member_card::shown_label`: `✓ Footer` once done), else `Working…` or
/// `Idle`.
fn resting_line(app: &App, member: &AgentSummary) -> MemberLine {
    let said = shown_label(member).unwrap_or_else(|| {
        if app.agent_thinking(member) {
            WORKING
        } else {
            IDLE
        }
        .to_string()
    });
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
/// abbreviation of the permanent agent it is an instance of
/// ([`App::channel_member_code`]).
pub(super) fn member_code<'a>(app: &'a App, member: &'a AgentSummary) -> Option<&'a str> {
    app.channel_member_code(member)
}
