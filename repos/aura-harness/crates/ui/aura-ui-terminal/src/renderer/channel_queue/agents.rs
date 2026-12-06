//! QUEUE's agent links: the code each entry's agent is shown by, which
//! agent it opens, and where it is on screen in an entry's detail. The
//! code is [`App::queue_owner`]'s, so the row, the detail and the modal
//! show the same one MEMBERS and the chat do. The link itself is a chat
//! agent link (`aura-agent:<id>`, #175), so its click and hover are the
//! chat's, and a click opens the agent in the main panel as a code in the
//! chat does.

use crate::events::MergeEntryView;
use crate::renderer::text::display_width;
use crate::App;
use ratatui::{layout::Rect, text::Line};
use std::collections::HashMap;

/// The agent that pushed an entry, as the queue shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::renderer) struct QueueAgent {
    /// What the queue shows: the agent's code (`RUS376`), else its label
    pub code: String,
    /// The agent's id, which its link opens, when the app can open it
    pub id: Option<String>,
}

/// The agent of each entry of the open channel's queue, by entry id.
pub(super) fn targets(app: &App) -> HashMap<String, QueueAgent> {
    let Some(queue) = app.open_channel_queue() else {
        return HashMap::new();
    };
    queue
        .entries
        .iter()
        .filter_map(|entry| {
            let owner = app.queue_owner(entry)?;
            let agent = QueueAgent {
                code: owner.code,
                id: owner.agent_id,
            };
            Some((entry.id.clone(), agent))
        })
        .collect()
}

/// What `entry`'s agent is shown by, and the agent it opens: from
/// from `agents` ([`targets`]) when it has the entry, else its label as
/// given, plain. `None` for an entry that names no agent.
pub(super) fn owner_of<'a>(
    agents: Option<&'a HashMap<String, QueueAgent>>,
    entry: &'a MergeEntryView,
) -> Option<(&'a str, Option<&'a str>)> {
    if let Some(agent) = agents.and_then(|agents| agents.get(&entry.id)) {
        return Some((agent.code.as_str(), agent.id.as_deref()));
    }
    let label = entry.agent.as_deref().map(str::trim)?;
    (!label.is_empty()).then_some((label, None))
}

/// Where the pointer takes the link on document line `line` in `area`:
/// when `narrow` (an agent link, on its name, so its label stays plain;
/// a button, on its own columns), the line's last span; any other link
/// its whole row, as before.
pub(super) fn on_last_span(lines: &[Line<'_>], line: usize, narrow: bool, area: Rect) -> Rect {
    let Some(spans) = lines.get(line).filter(|_| narrow).map(|line| &line.spans) else {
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
