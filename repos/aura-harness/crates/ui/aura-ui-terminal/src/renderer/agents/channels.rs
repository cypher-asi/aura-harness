//! The agents panel's CHANNELS tab: the list of channels, one row per
//! channel, its `#` in the icon column as a project has its folder, then
//! its slug and nothing else, and "+ New channel" pinned to the bottom
//! row:
//!
//! ```text
//!  #  zode
//!  #  docs
//!
//!  +  New channel
//! ```
//!
//! A channel's row is its handle: pressed and moved to another row it is
//! dragged there (see `app::apps::channels::drag`), lit while it goes,
//! with the edge it goes to underlined in the accent, as PROJECTS draws
//! its drags; let go where it went down, it opens the channel.
//!
//! Once the user has groups, the ungrouped channels come first and each
//! group follows under a blank row and its heading, the standard list
//! heading with its fold chevron (see `app::apps::channels::rows`):
//!
//! ```text
//!  #  zode
//!
//!  ▾  COMPANIES
//!  #  acme
//! ```
//!
//! The list is all the tab ever shows: the open channel's chat is in the
//! chat panel, and its members and details in the right column. The open
//! channel's row is lit, as PROJECTS lights the agent on screen.

use super::{split_pinned, working_icon};
use crate::app::{AgentsTab, ChannelRow, HoverTarget, PaneTab};
use crate::components::{cell_style, content_text, CellState, DropLine, ListHeading, StatusIcon};
use crate::events::ChannelSummary;
use crate::renderer::chrome::Body;
use crate::view::{ListItem, ListRow, ListView};
use crate::{App, Icon, Theme};
use ratatui::{layout::Rect, Frame};

/// What the list says when there are no channels.
const NO_CHANNELS: &str = "No channels yet.";

/// Draw the CHANNELS tab into `body`, the inside of the panel bordered by
/// `area`.
pub(super) fn render_channels(
    frame: &mut Frame,
    area: Rect,
    body: Rect,
    app: &mut App,
    theme: &Theme,
) {
    let (rows, pinned) = split_pinned(app, area, body);
    let visible = usize::from(rows.height);
    app.set_channel_rows_area(rows);
    app.set_new_channel_area(pinned);
    app.sync_channels_scroll(visible);
    let list = channels_list(app, (app.channels_scroll(), visible), theme);
    let tab = PaneTab::Agents(AgentsTab::Channels);
    Body::new(area, rows)
        .with_pinned(pinned)
        .draw_list(frame, app, (tab, list), theme);
}

/// The rows from `first`, `visible` of them: each channel, the open
/// channel's row lit, and each group's gap and heading, then
/// "+ New channel". While a channel is dragged its row stays lit and the
/// edge it goes to is underlined, as PROJECTS draws its drags.
fn channels_list(app: &App, (first, visible): (usize, usize), theme: &Theme) -> ListView {
    let lit = app.open_channel_row();
    let drag = app.channel_drag_hit();
    let rows = app
        .channel_rows()
        .iter()
        .enumerate()
        .skip(first)
        .take(visible)
        .map(|(index, row)| {
            let dragged = drag.as_ref().is_some_and(|d| d.dragged.contains(&index));
            let state = row_state(app, index, (lit == Some(index), dragged));
            list_row(app, row, (index, state), theme)
        })
        .collect();
    let total = app.channel_rows().len();
    let state = row_state(app, total, (false, false));
    let fg = cell_style(theme, state, content_text(theme)).text.fg;
    let icon = StatusIcon::new(app.icon(Icon::Add), fg.unwrap_or(theme.colors.muted));
    ListView {
        rows,
        first,
        total,
        empty: app.channels().is_empty().then(|| NO_CHANNELS.to_owned()),
        pinned: Some(ListItem::new(state, icon, "New channel")),
        drop: drag
            .and_then(|drag| drag.edge)
            .and_then(|edge| edge.checked_sub(1))
            .map(DropLine::Under),
        ..ListView::default()
    }
}

/// Row `row` of the list, row `index` drawn in `state`: a channel's item,
/// a blank gap, or a group's heading with its fold chevron and how many
/// channels it holds, lit while the pointer is on it.
fn list_row(
    app: &App,
    row: &ChannelRow,
    (index, state): (usize, CellState),
    theme: &Theme,
) -> ListRow {
    match row {
        ChannelRow::Channel(at) => app.channels().get(*at).map_or(ListRow::Blank, |channel| {
            ListRow::Item(channel_item(app, channel, state, theme))
        }),
        ChannelRow::Gap => ListRow::Blank,
        ChannelRow::Group(id) => {
            let Some(group) = app.channel_group(id) else {
                return ListRow::Blank;
            };
            let hovered = app.hover() == Some(HoverTarget::ChannelRow(index));
            let mut heading = ListHeading::foldable(group.name.clone(), !group.folded)
                .with_count(app.channel_group_count(id))
                .with_hover(hovered || state == CellState::Selected);
            heading.edit = app
                .group_rename()
                .filter(|rename| rename.id == *id)
                .map(|rename| rename.edit.clone());
            ListRow::Heading(heading)
        }
    }
}

/// Whether row `index` is lit, by the keyboard or as the open channel,
/// or under the pointer or dragged.
fn row_state(app: &App, index: usize, (selected, dragged): (bool, bool)) -> CellState {
    let hovered = dragged || app.hover() == Some(HoverTarget::ChannelRow(index));
    CellState::of(selected, hovered)
}

/// `#  slug`: a muted `#` in the icon column, then the channel's slug and
/// nothing else. A channel with a member at work shows the spinner in
/// place of its `#`.
fn channel_item(app: &App, channel: &ChannelSummary, state: CellState, theme: &Theme) -> ListItem {
    let busy = channel
        .members
        .iter()
        .any(|member| app.agent_thinking(member));
    let icon = if busy {
        working_icon(app, theme)
    } else {
        StatusIcon::new("#", theme.colors.muted)
    };
    ListItem::new(state, icon, channel.slug.clone())
}
