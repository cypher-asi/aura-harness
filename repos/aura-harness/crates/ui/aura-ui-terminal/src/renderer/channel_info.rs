//! A channel's INFO: what the channel is. Its slug, title and description,
//! who coordinates it, its members, the project its agents work in and
//! where the members it starts run. Every part, the channel itself
//! included, is a section under the one list heading MEMBERS' ACTIVE and
//! ARCHIVED have ([`ListHeading`]): a click on it folds or opens the
//! section, and each channel remembers which are folded. Its details sit
//! on lines under the heading's label; an agent is a row with the dot of
//! how it stands (see `channel_side::member_dot`) and its code at the
//! right. The CHANNEL heading ends in a copy button that copies the
//! `#slug`, and PROJECT, when the project has a folder, one that copies
//! the folder; a click on either copies without folding the section. No
//! blank row sits between one section's content and the next heading.
//! Nothing is bold. A right click anywhere in it opens the
//! channel's menu, whose "Edit channel…" changes the project and where
//! agents run.
//!
//! ```text
//!  ▾  CHANNEL                           ⧉
//!     #zode
//!     Zode release
//!     Ship the zode crate and its docs.
//!  ▾  COORDINATOR
//!  ●  Coordinator                       CO
//!  ▾  MEMBERS
//!     2 agents
//!  ●  Coordinator                       CO
//!  ●  rust-engineer                   REN4
//!  ▸  PROJECT                           ⧉
//!  ▾  AGENTS RUN
//!     In the cloud
//! ```
//!
//! Without a project, PROJECT says so, wrapped to the column:
//!
//! ```text
//!  ▾  PROJECT
//!     No project — agents work in the channel's folder
//! ```

use super::agents::projects::spawn_guides;
use super::channel_archive::code_width;
use super::channel_side::{member_code, member_dot, member_name};
use super::chrome::Body;
use super::modals::placement_name;
use crate::app::{CopyKey, CopySpot, HoverTarget, InfoSection, Pane};
use crate::components::{CellState, CopyButton, CopyVariant, Info, ListHeading, StatusIcon, Value};
use crate::design::ButtonSize;
use crate::events::{AgentSummary, ChannelSummary};
use crate::host::PlacementView;
use crate::view::{ListItem, ListRow, ListView, RowEnd};
use crate::{App, PaneTab, SidePanelTab, Theme};
use ratatui::{
    layout::Rect,
    text::{Line, Span},
    Frame,
};

/// The blank before a detail line, which brings it under the heading's
/// label: the side padding a document has.
const DETAIL_LEAD: &str = "  ";

/// Draw what the open channel is into `inner`, the body below the tab bar
/// of the panel bordered by `area`, and record where its headings went.
/// Without an open channel there is nothing to draw.
pub(super) fn render_channel_info(
    frame: &mut Frame,
    area: Rect,
    inner: Rect,
    app: &mut App,
    theme: &Theme,
) {
    app.set_channel_info_headings(Vec::new());
    let Some(channel) = app.open_channel().cloned() else {
        return;
    };
    // A list of single-line rows, as every side panel's: at a taller
    // pitch its headings and lines are as tall as the other lists' rows.
    let body = Body::list(app, area, inner);
    let rows = info_rows(app, &channel, body.text_width(), theme);
    let total = rows.len();
    let first = app.sync_channel_info_scroll(total, body.visible());
    app.set_document_rows(Pane::Side, body.rows(), first);
    let shown: Vec<(Option<InfoSection>, ListRow)> =
        rows.into_iter().skip(first).take(body.visible()).collect();
    let headings: Vec<(InfoSection, Rect)> = shown
        .iter()
        .zip(body.rows().y..)
        .filter_map(|((section, _), y)| {
            let row = Rect {
                y,
                height: 1,
                ..body.rows()
            };
            Some(((*section)?, row))
        })
        .collect();
    record_copy_buttons(app, &channel, &shown, &headings);
    app.set_channel_info_headings(headings);
    let list = ListView {
        rows: shown.into_iter().map(|(_, row)| row).collect(),
        first,
        total,
        ..ListView::default()
    };
    let tab = PaneTab::Side(SidePanelTab::ChannelInfo);
    body.draw_list(frame, app, (tab, list), theme);
}

/// INFO's rows, each one screen row: every section's heading (marked
/// with its section), then its details while it is open, and no blank
/// row before the next heading. A detail line's text is `text` columns
/// wide.
fn info_rows(
    app: &App,
    channel: &ChannelSummary,
    text: usize,
    theme: &Theme,
) -> Vec<(Option<InfoSection>, ListRow)> {
    let mut rows = Vec::new();
    for section in InfoSection::ALL {
        let open = app.channel_info_open(section);
        let hovered = app.hover() == Some(HoverTarget::ChannelInfoHeading(section));
        let mut heading = ListHeading::foldable(section.title(), open).with_hover(hovered);
        if copy_text(channel, section).is_some() {
            heading = heading.with_button(copy_button(app, section));
        }
        rows.push((Some(section), ListRow::Heading(heading)));
        if open {
            let details = section_rows(app, channel, section, text, theme);
            rows.extend(details.into_iter().map(|row| (None, row)));
        }
    }
    rows
}

/// What the copy button on `section`'s heading copies, and what that is:
/// the channel's `#slug`, and the project's folder when it has one.
/// `None` for a section without a button.
fn copy_text(channel: &ChannelSummary, section: InfoSection) -> Option<(String, &'static str)> {
    match section {
        InfoSection::Channel => Some((format!("#{}", channel.slug), "the channel's name")),
        InfoSection::Project => channel
            .project
            .as_ref()
            .map(|project| project.folder.clone())
            .filter(|folder| !folder.is_empty())
            .map(|folder| (folder, "the project's folder")),
        _ => None,
    }
}

/// The copy button on `section`'s heading: the copy icon alone, lit under
/// the pointer, a check for a moment after it copied.
fn copy_button(app: &App, section: InfoSection) -> CopyButton {
    let key = CopyKey::ChannelInfo(section);
    CopyButton::new(CopyVariant::IconOnly, ButtonSize::Small)
        .with_hover(app.hover() == Some(HoverTarget::CopyButton(key)))
        .with_copied(app.copied_recently(key))
}

/// Record where the copy buttons on the headings on screen went, each
/// heading in `headings` drawn as its row of `shown`.
fn record_copy_buttons(
    app: &mut App,
    channel: &ChannelSummary,
    shown: &[(Option<InfoSection>, ListRow)],
    headings: &[(InfoSection, Rect)],
) {
    let icons = app.host_icons();
    for (section, row) in headings {
        let heading = shown.iter().find_map(|(at, drawn)| match drawn {
            ListRow::Heading(heading) if *at == Some(*section) => Some(heading),
            _ => None,
        });
        let Some(heading) = heading else { continue };
        let (Some(button), Some(columns)) = (
            heading.button,
            heading.button_columns(usize::from(row.width)),
        ) else {
            continue;
        };
        let Some((text, what)) = copy_text(channel, *section) else {
            continue;
        };
        let at = |column: usize| {
            row.x
                .saturating_add(u16::try_from(column).unwrap_or(u16::MAX))
        };
        let area = Rect::new(
            at(columns.start),
            row.y,
            at(columns.end) - at(columns.start),
            1,
        );
        let key = CopyKey::ChannelInfo(*section);
        let drawn = button.text(icons);
        app.add_copy_button(CopySpot {
            area,
            key,
            text,
            what,
            drawn,
        });
    }
}

/// What `section` says, a row a line.
fn section_rows(
    app: &App,
    channel: &ChannelSummary,
    section: InfoSection,
    text: usize,
    theme: &Theme,
) -> Vec<ListRow> {
    let mut info = Info::new(text, theme).side_panel();
    let mut agents = Vec::new();
    match section {
        InfoSection::Channel => channel_lines(&mut info, channel),
        InfoSection::Coordinator => {
            let coordinator =
                (channel.members.iter()).position(|member| member.id == channel.coordinator_id);
            match coordinator {
                Some(index) => agents.push(index),
                None => info.text("Not listed", Value::Quiet),
            }
        }
        InfoSection::Members => {
            let count = (channel.members.iter())
                .filter(|member| member.system.is_none())
                .count();
            let unit = if count == 1 { "agent" } else { "agents" };
            info.text(&format!("{count} {unit}"), Value::Quiet);
            agents.extend(0..channel.members.len());
        }
        InfoSection::Project => project_lines(&mut info, channel),
        InfoSection::Placement => placement_lines(&mut info, channel),
    }
    let mut rows: Vec<ListRow> = (info.into_lines().into_iter())
        .map(|line| ListRow::Lines(vec![detail_line(line)]))
        .collect();
    let codes = code_width(app, channel);
    rows.extend(agents.into_iter().map(|index| {
        let tree = section == InfoSection::Members;
        ListRow::Item(agent_item(
            app,
            (&channel.members, index),
            (tree, codes),
            theme,
        ))
    }));
    rows
}

/// `line` of an [`Info`] moved right by its side padding, so its text
/// starts under a heading's label.
fn detail_line(line: Line<'static>) -> Line<'static> {
    let mut spans = vec![Span::raw(DETAIL_LEAD)];
    spans.extend(line.spans);
    Line::from(spans)
}

/// Member `index` of `members` as an agent row: its dot, its name, its
/// code at the right in a column `codes` wide; under the member that
/// spawned it, on the tree's lines, when `tree`.
fn agent_item(
    app: &App,
    (members, index): (&[AgentSummary], usize),
    (tree, codes): (bool, usize),
    theme: &Theme,
) -> ListItem {
    let member = &members[index];
    let nested = tree && member.depth > 0;
    let icon = if nested {
        StatusIcon::new("", theme.colors.muted)
    } else {
        member_dot(app, member, theme)
    };
    ListItem {
        guides: tree.then(|| spawn_guides(members, index)),
        end: Some(RowEnd::Code {
            code: member_code(app, member).map(str::to_owned),
            column: codes,
        }),
        ..ListItem::new(CellState::of(false, false), icon, member_name(member))
    }
}

/// The `#slug`, then the title and description when it has them.
fn channel_lines(info: &mut Info<'_>, channel: &ChannelSummary) {
    info.item(&format!("#{}", channel.slug), None);
    if !channel.title.trim().is_empty() {
        info.text(&channel.title, Value::Plain);
    }
    if !channel.description.trim().is_empty() {
        info.text(&channel.description, Value::Quiet);
    }
}

/// The project and its folder, or that the channel has none. A project
/// the app no longer lists comes without a folder.
fn project_lines(info: &mut Info<'_>, channel: &ChannelSummary) {
    match &channel.project {
        Some(project) => info.item(
            &project.name,
            Some(project.folder.as_str()).filter(|folder| !folder.is_empty()),
        ),
        None => info.text(NO_PROJECT, Value::Quiet),
    }
}

/// Where the members the channel starts run. A cloud channel without a
/// project it can use (none, or one the app no longer lists, which comes
/// without a folder) starts them locally.
fn placement_lines(info: &mut Info<'_>, channel: &ChannelSummary) {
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
