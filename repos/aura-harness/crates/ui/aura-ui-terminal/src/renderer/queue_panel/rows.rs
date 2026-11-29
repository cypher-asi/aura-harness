//! What a queued entry says on its two rows: a headline, then a muted
//! line saying what it is and who sent it.
//!
//! ```text
//!  › RE36 replied: Parser done
//!    reply from RE36, Reviewer
//!  › Fix the footer links
//!    your message · 3 lines
//!  › ! cargo test
//!    command
//! ```

use crate::events::QueuedItemView;
use aura_ui::inbox;

/// The marker before each entry's headline.
pub(super) const MARK: &str = "› ";

/// An entry's first row: an inbox message's folded summary, the first
/// line of the user's message, or the label of other work.
pub(super) fn headline(item: &QueuedItemView) -> String {
    if let Some(folded) = inbox::fold(&item.text) {
        return folded.summary.to_string();
    }
    item.text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// An entry's second row: what it is and who sent it.
pub(super) fn detail(item: &QueuedItemView) -> String {
    if let Some(folded) = inbox::fold(&item.text) {
        let kind = folded.kind.label();
        return match inbox::sender(&item.text) {
            Some(from) => format!("{kind} from {from}"),
            None => kind.to_string(),
        };
    }
    if !item.editable {
        return if item.text.starts_with('!') {
            "command".to_string()
        } else {
            "work".to_string()
        };
    }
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

/// Counts after the header's total: entries from agents and work that
/// isn't a message, when there are any.
pub(super) fn counts(items: &[QueuedItemView]) -> Vec<String> {
    let from_agents = items
        .iter()
        .filter(|i| inbox::fold(&i.text).is_some())
        .count();
    let work = items
        .iter()
        .filter(|i| !i.editable && inbox::fold(&i.text).is_none())
        .count();
    let mut out = Vec::new();
    if from_agents > 0 {
        out.push(format!("{from_agents} from agents"));
    }
    match work {
        0 => {}
        1 => out.push("1 command".to_string()),
        n => out.push(format!("{n} commands")),
    }
    out
}
