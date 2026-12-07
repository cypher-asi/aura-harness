//! The HISTORY tab of an open channel's side panel: every message the user
//! sent in the channel and every merge that landed in its queue, newest
//! first, under a foldable heading for each day they were sent or landed
//! on (see `day_heading`), drawn as MEMBERS draws its members, two rows
//! each, the heading one row with the day's first item right under it. A
//! click on a heading folds or opens its day.
//!
//! ```text
//!  ▾  TODAY
//!  ●  Make the footer links open in a new tab
//!     20:31 · to members
//!  ●  Landed aura/footer-links
//!     19:02 · merged into main · RUS3
//!  ●  Plan the parser rewrite and split it…
//!     11-27 09:12 · to the coordinator
//!  ●  Split the lexer from the parser
//!     11-27 09:05 · plan · RUS3
//! ```
//!
//! The first row is a list row: the neutral gray dot every agent row of
//! the channel panel starts with, in the icon column, then what it says.
//! The second row is the muted detail row MEMBERS draws under each
//! member: when it was sent and where it went (to the members, to the
//! coordinator, or a `/plan` request with the code of the member planning
//! it). A landed merge has the green done dot instead and says what it
//! merged into and who pushed it. Nothing is bold.
//!
//! A message longer than [`POST_SUMMARY_MIN_CHARS`] shows its one-line
//! summary once the session sent one, else the message cut at a word.
//! Line breaks fold into spaces. The time is local: the minute for today,
//! the month, day and minute before. The pointer lights the item under
//! it; on a landed merge's name it underlines the name and opens the
//! merge's hover card (`merge_card`), as QUEUE's title does.

use super::chrome::{Body, ScrollView};
use super::day_heading::day_heading;
use super::side_list::render_empty;
use super::text::display_width;
use crate::animation::AURA_WIDTH;
use crate::app::days::{self, DayRow};
use crate::app::{DayList, HistoryItem, HistoryKind, HoverTarget, HISTORY_ROWS};
use crate::components::{CellState, StatusDot, StatusIcon, ROW_INSET};
use crate::events::{wants_summary, ChannelSummary, POST_SUMMARY_MIN_CHARS};
use crate::view::{ListItem, ListRow, ListView, SecondRow};
use crate::{App, PaneTab, SidePanelTab, Theme};
use chrono::{DateTime, Local};
use ratatui::{layout::Rect, Frame};

/// What HISTORY says before the user posts in the channel.
pub(super) const NO_MESSAGES: &str = "Nothing yet. What you post in this channel and the merges that land are listed here, newest first; pick one to jump to it.";

/// Draw the open channel's history into `inner`, the body below the tab
/// bar of the panel bordered by `area`.
pub(super) fn render_channel_history(
    frame: &mut Frame,
    area: Rect,
    inner: Rect,
    app: &mut App,
    theme: &Theme,
) {
    app.set_channel_history_rows(None);
    let Some(channel) = app.open_channel().cloned() else {
        return;
    };
    let items = app.channel_history();
    if items.is_empty() {
        render_empty(frame, inner, NO_MESSAGES, theme);
        return;
    }
    let body = Body::items(app, (area, inner), HISTORY_ROWS);
    app.set_channel_history_rows(Some(body.rows()));
    let all = app.channel_history_rows(&items);
    let first = app.sync_channel_history_scroll(&all, &items, body.visible());
    let width = body.width();
    let mut rows = Vec::new();
    let mut used = 0;
    for (at, &row) in all.iter().enumerate().skip(first) {
        // A row that starts on screen is kept whole; the body clips it.
        if used >= body.visible() {
            break;
        }
        used += days::day_row_lines(row, HISTORY_ROWS);
        rows.push(match row {
            DayRow::Day(day) => {
                let open = app.channel_day_open(DayList::History, day);
                let hovered = app.hover() == Some(HoverTarget::ChannelHistoryRow(at));
                ListRow::Heading(day_heading(day, open, hovered))
            }
            DayRow::Item(index) => {
                let item = (at, &items[index]);
                ListRow::Item(history_item(app, &channel, item, width, theme))
            }
        });
    }
    let list = ListView {
        rows,
        first,
        total: all.len(),
        ..ListView::default()
    };
    let scroll = ScrollView {
        total: days::line_of(&all, HISTORY_ROWS, all.len()),
        visible: body.visible(),
        first: days::line_of(&all, HISTORY_ROWS, first),
    };
    let tab = PaneTab::Side(SidePanelTab::ChannelHistory);
    body.draw_rows(frame, app, (tab, list), scroll, theme);
}

/// An item on row `index` of the list: the dot and what it says, then,
/// muted, when it was sent and where it went.
fn history_item(
    app: &App,
    channel: &ChannelSummary,
    (index, item): (usize, &HistoryItem),
    width: usize,
    theme: &Theme,
) -> ListItem {
    let on_name = app.hover() == Some(HoverTarget::ChannelHistoryMerge(index));
    let hovered = on_name || app.hover() == Some(HoverTarget::ChannelHistoryRow(index));
    let state = CellState::of(false, hovered);
    let room = width.saturating_sub(2 * ROW_INSET + AURA_WIDTH + 1);
    let dot = match item.kind {
        HistoryKind::Merge => StatusDot::Ok,
        HistoryKind::Post | HistoryKind::Typed | HistoryKind::Plan => StatusDot::Waiting,
    };
    let icon = StatusIcon::new(dot.glyph(), dot.color(theme));
    ListItem {
        second: Some(SecondRow {
            guides: String::new(),
            text: detail_text(channel, item),
            color: theme.colors.muted,
        }),
        name_underlined: on_name,
        ..ListItem::new(state, icon, shown_text(item, room))
    }
}

/// An item's second row: `20:31 · to members`, `… · to the
/// coordinator`, `… · plan · RUS3` with the code of the member planning
/// it, when it is still in the channel, or for a landed merge `… · merged
/// into main · RUS3` with the agent that pushed it, when known.
pub(super) fn detail_text(channel: &ChannelSummary, item: &HistoryItem) -> String {
    let to = match item.kind {
        HistoryKind::Merge => merged_into(item),
        HistoryKind::Post => "to members".to_string(),
        HistoryKind::Typed => "to the coordinator".to_string(),
        HistoryKind::Plan => {
            let planner = item.planner.as_deref().and_then(|id| {
                let member = channel.members.iter().find(|member| member.id == id)?;
                member.code.clone().or_else(|| Some(member.name.clone()))
            });
            planner.map_or_else(|| "plan".to_string(), |code| format!("plan · {code}"))
        }
    };
    let time = compact_time(item.at_ms);
    if time.is_empty() {
        to
    } else {
        format!("{time} · {to}")
    }
}

/// Where a landed merge went: `merged into main · RUS3`.
fn merged_into(item: &HistoryItem) -> String {
    let Some(landed) = &item.landed else {
        return "merged".to_string();
    };
    let target = &landed.target;
    match landed.agent.as_deref() {
        Some(agent) => format!("merged into {target} · {agent}"),
        None => format!("merged into {target}"),
    }
}

/// What an item shows in `room` columns: its summary when it has one and
/// is long enough to want one, else its text, cut at a word to fit.
pub(crate) fn shown_text(item: &HistoryItem, room: usize) -> String {
    let text = item
        .summary
        .as_deref()
        .filter(|_| wants_summary(&item.text))
        .unwrap_or(&item.text);
    // A channel's mention reads as its `#slug`, not its markdown.
    let text = aura_ui::channel_mention::plain(text);
    let folded = text.split_whitespace().collect::<Vec<_>>().join(" ");
    // Without a summary, a long message is cut by the threshold too, so
    // a wide panel doesn't show what the summary would replace.
    let room = if item.summary.is_none() && wants_summary(&item.text) {
        room.min(POST_SUMMARY_MIN_CHARS)
    } else {
        room
    };
    cut_at_word(&folded, room)
}

/// `text` when it fits in `room` columns, else cut back to its last word
/// that fits (or mid-word when the first doesn't), ending in `…`.
pub(super) fn cut_at_word(text: &str, room: usize) -> String {
    if display_width(text) <= room {
        return text.to_string();
    }
    let mut kept = String::new();
    let mut used = 0;
    let mut at_break = false;
    for c in text.chars() {
        let w = display_width(c.encode_utf8(&mut [0; 4]));
        if used + w + 1 > room {
            // Cut where a word ends: what was kept is whole words.
            at_break = c == ' ';
            break;
        }
        used += w;
        kept.push(c);
    }
    if !at_break {
        if let Some(space) = kept.rfind(' ').filter(|&at| at > 0) {
            kept.truncate(space);
        }
    }
    let kept = kept.trim_end_matches([' ', ',', ';', ':', '.']);
    format!("{kept}…")
}

/// `at_ms` in local time: `HH:MM` today, `MM-DD HH:MM` before.
pub(super) fn compact_time(at_ms: u64) -> String {
    let Some(at) = i64::try_from(at_ms)
        .ok()
        .and_then(DateTime::from_timestamp_millis)
    else {
        return String::new();
    };
    let local = at.with_timezone(&Local);
    if local.date_naive() == Local::now().date_naive() {
        local.format("%H:%M").to_string()
    } else {
        local.format("%m-%d %H:%M").to_string()
    }
}
