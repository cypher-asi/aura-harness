//! QUEUE's agent links: which entry's agent the app can open, the code
//! it is shown by, and where it is on screen in an entry's detail. The
//! link itself is a chat agent link (`aura-agent:<id>`, #175), so its
//! click and hover are the chat's, and a click opens the agent in the
//! main panel as a code in the chat does.

use crate::renderer::text::display_width;
use crate::App;
use ratatui::{layout::Rect, text::Line};
use std::collections::HashMap;

/// An agent an entry's label names, as the app knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::renderer) struct QueueAgent {
    /// The agent's id, which its link opens
    pub id: String,
    /// The agent's code (`RUS376`), when it has one
    pub code: Option<String>,
}

impl QueueAgent {
    /// What the queue shows for the agent `label` names: its code, so a
    /// local agent's name (`rust-engineer #376`) reads as the code other
    /// lists show it by; else the label itself.
    pub(in crate::renderer) fn shown<'a>(&'a self, label: &'a str) -> &'a str {
        self.code
            .as_deref()
            .map(str::trim)
            .filter(|code| !code.is_empty())
            .unwrap_or_else(|| label.trim())
    }
}

/// The agent each entry's agent label opens, by label, for the entries
/// of the open channel's queue whose agent the app can open.
pub(super) fn targets(app: &App) -> HashMap<String, QueueAgent> {
    let Some(queue) = app.open_channel_queue() else {
        return HashMap::new();
    };
    queue
        .entries
        .iter()
        .filter_map(|entry| entry.agent.as_deref())
        .filter_map(|label| {
            let id = app.agent_link_target(label)?;
            let code = app.known_agent(&id).and_then(|agent| agent.code.clone());
            Some((label.to_string(), QueueAgent { id, code }))
        })
        .collect()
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
