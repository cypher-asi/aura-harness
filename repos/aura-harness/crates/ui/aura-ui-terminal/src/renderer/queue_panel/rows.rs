//! What a queued entry says on its two rows: a headline, then a muted
//! line saying what it is and who sent it.
//!
//! ```text
//!  ●  RE36 replied: Parser done
//!     reply from RE36, Reviewer
//!  ●  Your queued push of `aura/x` would conflict with `main`
//!     notice · urgent
//!  ●  Fix the footer links
//!     your message · 3 lines
//!  ●  ! cargo test
//!     command
//! ```

use crate::events::QueuedItemView;
use aura_ui::inbox;

/// What the merge queue's warnings open with, which their headline
/// leaves out.
const HEADS_UP: &str = "Heads-up from the merge queue: ";

/// What a queued entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A message from another agent's inbox
    Inbox,
    /// A notice from the harness ([`inbox::HARNESS_LABEL`])
    Notice,
    /// A message the user wrote
    Users,
    /// A command or other work
    Work,
}

fn kind_of(item: &QueuedItemView) -> Kind {
    if inbox::fold(&item.text).is_some() {
        Kind::Inbox
    } else if item.text.starts_with(inbox::HARNESS_LABEL) {
        Kind::Notice
    } else if item.editable {
        Kind::Users
    } else {
        Kind::Work
    }
}

/// An entry's first row: an inbox message's folded summary, what a
/// notice is about, the first line of the user's message, or the label
/// of other work.
pub(super) fn headline(item: &QueuedItemView) -> String {
    if let Some(folded) = inbox::fold(&item.text) {
        return folded.summary.to_string();
    }
    let Some(notice) = item.text.strip_prefix(inbox::HARNESS_LABEL) else {
        return first_line(&item.text).to_string();
    };
    let line = first_line(notice);
    line.strip_prefix(HEADS_UP)
        .map_or_else(|| line.to_string(), upper_first)
}

/// An entry's second row: what it is and who sent it, and whether it
/// waits ahead of the others when someone else sent it.
pub(super) fn detail(item: &QueuedItemView) -> String {
    let urgent = if item.urgent { " · urgent" } else { "" };
    match kind_of(item) {
        Kind::Inbox => {
            let kind = inbox::fold(&item.text).map_or("message", |f| f.kind.label());
            match inbox::sender(&item.text) {
                Some(from) => format!("{kind} from {from}{urgent}"),
                None => format!("{kind}{urgent}"),
            }
        }
        Kind::Notice => format!("notice{urgent}"),
        Kind::Work if item.text.starts_with('!') => "command".to_string(),
        Kind::Work => "work".to_string(),
        Kind::Users => {
            let lines = item
                .text
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count();
            if lines > 1 {
                format!("your message · {lines} lines")
            } else {
                "your message".to_string()
            }
        }
    }
}

/// Counts after the header's total: entries from agents, notices from
/// the harness and work that isn't a message, when there are any.
pub(super) fn counts(items: &[QueuedItemView]) -> Vec<String> {
    let count = |kind: Kind| items.iter().filter(|i| kind_of(i) == kind).count();
    let mut out = Vec::new();
    let from_agents = count(Kind::Inbox);
    if from_agents > 0 {
        out.push(format!("{from_agents} from agents"));
    }
    match count(Kind::Notice) {
        0 => {}
        1 => out.push("1 notice".to_string()),
        n => out.push(format!("{n} notices")),
    }
    match count(Kind::Work) {
        0 => {}
        1 => out.push("1 command".to_string()),
        n => out.push(format!("{n} commands")),
    }
    out
}

/// The first line of `text` with anything on it, trimmed.
fn first_line(text: &str) -> &str {
    text.lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default()
        .trim()
}

/// `text` with its first letter upper case.
fn upper_first(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}
