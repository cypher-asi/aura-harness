//! The agents panel's CHANNELS tab: the search row, whose `+` makes a
//! new channel, then the list of channels, one row per channel, its `#`
//! in the icon column as a project has its folder, then its slug, and at
//! its right end how many of its agents are at work, while any are
//! (`app::apps::channels::active`):
//!
//! ```text
//!  ⌕  Search channels          +
//!  ⠹  zode                     2
//!  #  docs
//! ```
//!
//! The pointer on that count opens the card of those agents
//! (`renderer::channel_active_card`).
//!
//! What is typed in the search row keeps the channels whose slug holds
//! it (see `app::apps::channels::rows`).
//!
//! A channel's row and a group's heading are handles: pressed and moved
//! to another row, the channel is dragged there, into, between or out of
//! groups, and the group with its channels among the groups (see
//! `app::apps::channels::drag`). What is dragged is lit while it goes,
//! with the edge it goes to underlined in the accent, as PROJECTS draws
//! its drags; let go where it went down, it opens the channel or folds
//! the group.
//!
//! Once the user has groups, the ungrouped channels come first and each
//! group follows under its heading, in the user's order, the standard
//! list heading with its fold chevron, with no blank row above it (see
//! `app::apps::channels::rows`):
//!
//! ```text
//!  #  zode
//!  ▾  COMPANIES
//!  #  acme
//! ```
//!
//! A new channel whose repo the session is setting up has a row after
//! the ungrouped channels, where it will be listed once it is made: the
//! spinner, its slug, and `setting up` at the right end
//! (`app::apps::channels::setups`):
//!
//! ```text
//!  ⠹  site          setting up
//! ```
//!
//! The list is all the tab ever shows: the open channel's chat is in the
//! chat panel, and its members and details in the right column. The open
//! channel's row is lit, as PROJECTS lights the agent on screen.

use super::{search_row, split_search, working_icon};
use crate::app::list_search::SearchList;
use crate::app::{AgentsTab, ChannelRow, HoverTarget, PaneTab};
use crate::components::{CellState, DropLine, ListHeading, StatusIcon};
use crate::events::ChannelSummary;
use crate::renderer::chrome::Body;
use crate::view::{ListItem, ListRow, ListView, RowEnd};
use crate::{App, Theme};
use ratatui::{layout::Rect, Frame};

/// What the list says when there are no channels.
const NO_CHANNELS: &str = "No channels yet.";

/// How a set-up's row ends.
pub(crate) const SETTING_UP: &str = "setting up";

/// Draw the CHANNELS tab into `body`, the inside of the panel bordered by
/// `area`.
pub(super) fn render_channels(
    frame: &mut Frame,
    area: Rect,
    body: Rect,
    app: &mut App,
    theme: &Theme,
) {
    let split = split_search(app, (area, body), 1, false);
    let rows = split.rows;
    let visible = usize::from(rows.height);
    let new_row = app.channel_rows().len();
    let add = app.hover() == Some(HoverTarget::ChannelRow(new_row));
    let (search, plus) = search_row(app, SearchList::Channels, split.search, Some(add));
    app.set_channel_rows_area(rows);
    app.set_new_channel_area(plus);
    app.sync_channels_scroll(visible);
    app.record_rename_field();
    let list = ListView {
        search: Some(search),
        ..channels_list(app, (app.channels_scroll(), visible), theme)
    };
    let tab = PaneTab::Agents(AgentsTab::Channels);
    Body::new(area, rows)
        .with_search(split.search)
        .draw_list(frame, app, (tab, list), theme);
}

/// The rows from `first`, `visible` of them: each channel, the open
/// channel's row lit, and each group's heading. While a channel or group
/// is dragged its rows stay lit and the edge they go to is underlined, as
/// PROJECTS draws its drags.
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
            list_row(app, row, state, theme)
        })
        .collect();
    let total = app.channel_rows().len();
    ListView {
        rows,
        first,
        total,
        empty: (app.channels().is_empty() && app.channel_setups().is_empty())
            .then(|| NO_CHANNELS.to_owned()),
        drop: drag
            .and_then(|drag| drag.edge)
            .and_then(|edge| edge.checked_sub(1))
            .map(DropLine::Under),
        ..ListView::default()
    }
}

/// Row `row` of the list, drawn in `state`: a channel's item or a group's
/// heading with its fold chevron and how many channels it holds, lit
/// while the pointer is on it or it is dragged.
fn list_row(app: &App, row: &ChannelRow, state: CellState, theme: &Theme) -> ListRow {
    match row {
        ChannelRow::Channel(at) => app.channels().get(*at).map_or(ListRow::Blank, |channel| {
            ListRow::Item(channel_item(app, channel, state, theme))
        }),
        ChannelRow::Setup(at) => app
            .channel_setups()
            .get(*at)
            .map_or(ListRow::Blank, |setup| {
                let icon = working_icon(app, &format!("setup:{}", setup.slug), theme);
                let mut item = ListItem::new(state, icon, setup.slug.clone());
                item.end = Some(RowEnd::Text(SETTING_UP.to_owned()));
                ListRow::Item(item)
            }),
        ChannelRow::Group(id) => {
            let Some(group) = app.channel_group(id) else {
                return ListRow::Blank;
            };
            let mut heading = ListHeading::foldable(group.name.clone(), !group.folded)
                .with_count(app.channel_group_count(id))
                .with_hover(state != CellState::Normal);
            heading.edit = app
                .group_rename()
                .filter(|rename| rename.id == *id)
                .map(|rename| crate::components::HeadingEdit {
                    start: app.field_start(crate::app::FieldId::GroupRename),
                    ..rename.heading_edit()
                });
            ListRow::Heading(heading)
        }
    }
}

/// Whether row `index` is lit, by the keyboard or as the open channel,
/// or under the pointer or dragged.
fn row_state(app: &App, index: usize, (selected, dragged): (bool, bool)) -> CellState {
    let hovered = dragged
        || matches!(
            app.hover(),
            Some(HoverTarget::ChannelRow(at) | HoverTarget::ChannelActive(at)) if at == index
        );
    CellState::of(selected, hovered)
}

/// `#  slug`: a muted `#` in the icon column, then the channel's slug. A
/// channel with a member at work shows the spinner in place of its `#`,
/// and ends in how many are at work.
fn channel_item(app: &App, channel: &ChannelSummary, state: CellState, theme: &Theme) -> ListItem {
    let busy = channel
        .members
        .iter()
        .any(|member| app.agent_thinking(member));
    let icon = if busy {
        working_icon(app, &channel.id, theme)
    } else {
        StatusIcon::new("#", theme.colors.muted)
    };
    let mut item = ListItem::new(state, icon, channel.slug.clone());
    item.end = app.channel_active_count(channel).map(RowEnd::Text);
    item
}
