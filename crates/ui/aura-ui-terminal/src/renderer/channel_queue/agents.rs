//! QUEUE's agent links: which entry's agent the app can open, where its
//! name is on screen in an entry's detail, and the tip shown while the
//! pointer is on it. The link itself is a chat agent link
//! (`aura-agent:<id>`, #175), so its click, hover and tip are the chat's.

use crate::app::agent_links::agent_link_id;
use crate::app::{HoverTarget, QueueLink};
use crate::renderer::text::display_width;
use crate::App;
use ratatui::{layout::Rect, text::Line};
use std::collections::HashMap;

/// The agent each entry's agent label opens, by id, for the entries of
/// the open channel's queue whose agent the app can open.
pub(super) fn targets(app: &App) -> HashMap<String, String> {
    let Some(queue) = app.open_channel_queue() else {
        return HashMap::new();
    };
    queue
        .entries
        .iter()
        .filter_map(|entry| entry.agent.as_deref())
        .filter_map(|label| Some((label.to_string(), app.agent_link_target(label)?)))
        .collect()
}

/// Where the pointer opens `url`, drawn on document line `line` in
/// `area`: an agent link only on its name, the fact's last span, so its
/// label stays plain; any other link on its whole row, as before.
pub(super) fn on_value(lines: &[Line<'_>], line: usize, url: &str, area: Rect) -> Rect {
    let Some(spans) = lines
        .get(line)
        .filter(|_| agent_link_id(url).is_some())
        .map(|line| &line.spans)
    else {
        return area;
    };
    let Some((value, lead)) = spans.split_last() else {
        return area;
    };
    let column = |spans: &[ratatui::text::Span<'_>]| {
        let width: usize = spans.iter().map(|span| display_width(&span.content)).sum();
        u16::try_from(width).unwrap_or(u16::MAX)
    };
    let x = area.x.saturating_add(column(lead));
    let width = column(std::slice::from_ref(value)).min(area.right().saturating_sub(x));
    Rect { x, width, ..area }
}

/// The tip of the agent link under the pointer, if any: its label and
/// the screen cell its name starts at.
pub(super) fn hovered_tip(
    app: &App,
    links: &[(QueueLink, Rect, String)],
) -> Option<(String, (u16, u16))> {
    let Some(HoverTarget::ChannelQueueLink(at)) = app.hover() else {
        return None;
    };
    let (_, area, url) = links.iter().find(|(key, _, _)| *key == at)?;
    let label = app.agent_link_label(agent_link_id(url)?)?;
    Some((label, (area.x, area.y)))
}
