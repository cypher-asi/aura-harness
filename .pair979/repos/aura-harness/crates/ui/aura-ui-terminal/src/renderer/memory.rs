//! The Kernel panel's MEMORY tab: the memories of the agent on screen,
//! and the history of the one opened.
//!
//! ```text
//!  ◆ Deploys go through staging, then prod
//!    2h ago · agent · edited
//!  ◆ The API runs on port 8080
//!    3d ago · user · added
//! ```
//!
//! Each memory takes two rows: its text in `list_primary`, then, muted,
//! when it last changed, by whom and how (`relative_time`, `detail_row`).
//! Opening one lists its transactions, oldest first: the record sequence,
//! the change, who made it and when, then what it said after. `← MEMORY`
//! above them goes back to the list.

use super::chrome::{Body, ScrollView};
use super::side_list::render_empty;
use crate::app::{HoverTarget, MEMORY_ROWS};
use crate::components::{
    list_primary, relative_time, Button, ButtonContent, CellState, StatusIcon,
};
use crate::design::{self, ButtonSize};
use crate::view::{ListItem, ListRow, ListView, SecondRow};
use crate::{App, PaneTab, RecordsTab, Theme};
use aura_core_types::memory::{Memory, MemoryAuthor, MemoryChange, MemoryPayload};
use chrono::{DateTime, Local, TimeZone};
use ratatui::{layout::Rect, style::Style, text::Line, Frame};

/// What MEMORY says before the agent keeps anything.
pub(super) const NO_MEMORIES: &str =
    "No memories yet. The agent keeps one with `remember`; each change is a record of its kernel.";

/// The button an open memory's history starts with, which goes back to
/// the list: a small [`Button`], lit under the pointer.
fn back_button(hovered: bool) -> Button {
    let content = ButtonContent::Mark("←", Some("MEMORY".to_owned()));
    Button::new(content, ButtonSize::Small).with_hover(hovered)
}

/// Draw the MEMORY tab into `inner`, the body below the tab bar of the
/// panel bordered by `area`.
pub(super) fn render_memory(
    frame: &mut Frame,
    area: Rect,
    inner: Rect,
    app: &mut App,
    theme: &Theme,
) {
    app.set_memory_rows(None);
    app.set_memory_back(None);
    let now = Local::now();
    if let Some(lines) = history_lines(app, &now, theme) {
        let body = Body::new(area, inner);
        let total = lines.len();
        let first = app.sync_memory_history_scroll(body.visible(), total);
        if first == 0 {
            let rows = body.rows();
            let back = Rect {
                height: rows.height.min(1),
                ..rows
            };
            app.set_memory_back(Some(back));
        }
        let shown: Vec<Line> = lines.into_iter().skip(first).take(body.visible()).collect();
        let view = ScrollView {
            total,
            visible: body.visible(),
            first,
        };
        let tab = PaneTab::Records(RecordsTab::Memory);
        body.draw_tab(frame, app, (tab, &shown), view, theme);
        return;
    }
    if app.memories().is_empty() {
        render_empty(frame, inner, NO_MEMORIES, theme);
        return;
    }
    draw_memory_list(frame, (area, inner), app, &now, theme);
}

/// The memories, two rows each, from the first that fits.
fn draw_memory_list(
    frame: &mut Frame,
    (area, inner): (Rect, Rect),
    app: &mut App,
    now: &DateTime<Local>,
    theme: &Theme,
) {
    let body = Body::items(app, (area, inner), MEMORY_ROWS);
    app.set_memory_rows(Some(body.rows()));
    // A panel too short for a memory's two rows still shows its text.
    let visible = (body.visible() / MEMORY_ROWS).max(1);
    let first = app.sync_memory_scroll(visible);
    let mut used = 0;
    let mut rows = Vec::new();
    for (index, memory) in app.memories().iter().enumerate().skip(first) {
        if used >= body.visible() {
            break;
        }
        rows.push(ListRow::Item(memory_item(app, (index, memory), now, theme)));
        used += MEMORY_ROWS;
    }
    let list = ListView {
        rows,
        first,
        total: app.memories().len(),
        ..ListView::default()
    };
    let scroll = ScrollView {
        total: app.memories().len() * MEMORY_ROWS,
        visible: body.visible(),
        first: first * MEMORY_ROWS,
    };
    let tab = PaneTab::Records(RecordsTab::Memory);
    body.draw_rows(frame, app, (tab, list), scroll, theme);
}

/// Memory `index`: its text, then when, by whom and how it last changed.
fn memory_item(
    app: &App,
    (index, memory): (usize, &Memory),
    now: &DateTime<Local>,
    theme: &Theme,
) -> ListItem {
    let hovered = app.hover() == Some(HoverTarget::MemoryRow(index));
    let state = CellState::of(false, hovered);
    let icon = StatusIcon::new("◆", design::icon_color(theme));
    ListItem {
        second: Some(SecondRow {
            guides: String::new(),
            text: detail_text(memory, now),
            color: theme.colors.muted,
        }),
        ..ListItem::new(state, icon, one_line(&memory.text))
    }
}

/// A memory's second row: `2h ago · agent · edited`, and its tags.
pub(super) fn detail_text(memory: &Memory, now: &DateTime<Local>) -> String {
    let how = if memory.changed_seq == memory.created_seq {
        "added"
    } else {
        "edited"
    };
    let mut text = format!(
        "{} · {} · {how}",
        ago(memory.changed_ms, now),
        author(memory.changed_by)
    );
    if !memory.tags.is_empty() {
        text.push_str(&format!(" · {}", memory.tags.join(", ")));
    }
    text
}

/// The open memory's history, oldest first, when one is open: the
/// [`back_button`], lit under the pointer, a title, then for each
/// transaction its change and who made it when, and the text it set.
fn history_lines(app: &App, now: &DateTime<Local>, theme: &Theme) -> Option<Vec<Line<'static>>> {
    let (id, memory, txs) = app.open_memory()?;
    let muted = Style::default().fg(theme.colors.muted);
    let back = back_button(app.hover() == Some(HoverTarget::MemoryBack));
    let mut lines = vec![
        Line::from(back.span(theme, false, Style::default())),
        Line::default(),
        Line::styled(
            format!(" {} · {} change(s)", short_id(&id.to_string()), txs.len()),
            muted,
        ),
        Line::styled(
            format!(" {}", memory.map_or("Removed.", |m| m.text.as_str())),
            list_primary(theme),
        ),
        Line::default(),
    ];
    for (seq, payload) in txs {
        lines.push(Line::styled(
            tx_line(*seq, payload, now),
            list_primary(theme),
        ));
        if let Some(text) = tx_text(payload, id) {
            lines.push(Line::styled(format!("     {}", one_line(text)), muted));
        }
    }
    Some(lines)
}

/// ` #12 edited · agent · 2h ago`.
pub(super) fn tx_line(seq: u64, payload: &MemoryPayload, now: &DateTime<Local>) -> String {
    let what = match &payload.change {
        MemoryChange::Add { .. } => "added",
        MemoryChange::Edit { .. } => "edited",
        MemoryChange::Remove { .. } => "removed",
        MemoryChange::Import { .. } => "imported",
    };
    format!(
        " #{seq} {what} · {} · {}",
        author(payload.by),
        ago(payload.at_ms, now)
    )
}

/// The text transaction `payload` set for memory `id`, if it set one.
fn tx_text(payload: &MemoryPayload, id: aura_core_types::MemoryId) -> Option<&str> {
    match &payload.change {
        MemoryChange::Add { text, .. } => Some(text),
        MemoryChange::Edit { text, .. } => text.as_deref(),
        MemoryChange::Remove { .. } => None,
        MemoryChange::Import { memories, .. } => memories
            .iter()
            .find(|memory| memory.id == id)
            .map(|memory| memory.text.as_str()),
    }
}

/// Who made a change, in a word.
pub(super) const fn author(by: MemoryAuthor) -> &'static str {
    match by {
        MemoryAuthor::Agent { .. } => "agent",
        MemoryAuthor::User => "user",
        MemoryAuthor::Extraction => "extracted",
        MemoryAuthor::Migration => "migrated",
    }
}

/// `ms` (Unix milliseconds) as `2h ago`.
fn ago(ms: u64, now: &DateTime<Local>) -> String {
    let then = i64::try_from(ms)
        .ok()
        .and_then(|ms| Local.timestamp_millis_opt(ms).single());
    then.map_or_else(String::new, |then| relative_time(&then, now))
}

fn short_id(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
