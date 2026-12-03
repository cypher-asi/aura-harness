//! An entry of QUEUE in full, in place of the list: the document QUEUE
//! showed for each entry before its entries were rows, for that entry
//! alone, so nothing about it is lost.
//!
//! ```text
//! ← QUEUE
//!
//! ● FAILED  a1b2c3d
//!   feat/parser
//!   Failing   parser::escapes
//!   ---- parser::escapes stdout ----
//!   assertion `left == right` failed
//!   Agent     RE36
//!   Queued    5 h ago
//!   Finished  2 minutes ago
//!   Attempts  2
//!   Overlaps  q4 feat/lexer (RE37): src/parser.rs
//!   cargo test failed: parser::escapes
//!   Queue again
//! ```
//!
//! `← QUEUE` goes back to the list, as Esc does. A broken target's
//! `BROKEN` comes first, then the entry: its state and sha, its branch
//! (a link to it on GitHub when the repo is there), the tests that failed
//! it and their output right under its branch, a running one's step and
//! progress and a waiting one's place in line, then its facts and what
//! can be done to it, each action a link. The pointer on a time shows it
//! in full; on the agent it is the chat's agent link.

use super::progress::{line_text, progress_text, LIVE_DUE};
use super::{broken_section, Marks, QueueDoc, QueueLook};
use crate::app::agent_links::AGENT_LINK_SCHEME;
use crate::app::{entry_actions, QUEUE_BACK_LINK};
use crate::components::{
    exact_time, parse_time, relative_time, relative_time_changes, truncate_line, Info, StatusDot,
    Value,
};
use crate::events::{queue_action_url, MergeEntryView, MergeQueueView, MergeStateView};
use crate::Theme;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;

/// The row the detail opens with, which goes back to the list.
pub(super) const BACK: &str = "← QUEUE";

/// Most lines of a failure's output the detail shows.
const EXCERPT_LINES: usize = 24;

/// `entry` of `queue` in full, `width` columns wide: `← QUEUE` (its
/// first link), a blank line, BROKEN, then the entry.
pub(super) fn detail_doc(
    queue: Option<&MergeQueueView>,
    entry: &MergeEntryView,
    width: usize,
    theme: &Theme,
    look: QueueLook<'_>,
) -> QueueDoc {
    let mut marks = Marks::new(look);
    let back_hovered = marks.next_hovered();
    marks.links.push((0, QUEUE_BACK_LINK.to_string()));
    let mut info = Info::new(width, theme).side_panel().wrap_values();
    let style = Style::default().fg(theme.colors.list_primary);
    let back = Line::styled(BACK, underlined(style, back_hovered));
    // `← QUEUE` leads. The section under it keeps a blank line before
    // itself, which is the blank the row used to be followed by, and
    // every line the rest of the document numbers already includes both.
    info.verbatim([back]);
    if let Some(queue) = queue {
        broken_section(&mut info, queue);
    }
    entry_lines(&mut info, queue, entry, theme, &mut marks);
    marks.into_doc(info.into_parts())
}

/// `style`, underlined while `hovered`.
fn underlined(style: Style, hovered: bool) -> Style {
    if hovered {
        style.add_modifier(Modifier::UNDERLINED)
    } else {
        style
    }
}

/// An entry as its own section: its header, its branch on a line of its
/// own, then its facts and its actions. The branch's line and page go in
/// `marks` when the branch opens one.
fn entry_lines(
    info: &mut Info<'_>,
    queue: Option<&MergeQueueView>,
    entry: &MergeEntryView,
    theme: &Theme,
    marks: &mut Marks,
) {
    let head = entry.head.trim();
    let note = (!head.is_empty()).then_some(head);
    info.marked_section(state_dot(entry.state), entry.state.label(), note);
    let branch = entry.branch.trim();
    match queue.and_then(|queue| queue.branch_url(branch)) {
        Some(url) => {
            let hovered = marks.next_hovered();
            marks.links.push((info.link(branch, hovered), url));
        }
        None if !branch.is_empty() => info.item(branch, None),
        None => {}
    }
    failure_first(info, entry, theme);
    live_facts(info, queue, entry, marks);
    entry_facts(info, entry, marks);
    action_lines(info, entry, marks);
}

/// What can be done to `entry` by hand, each a link of its own line
/// (`aura-queue:` links, which the tab sends as actions, not pages).
fn action_lines(info: &mut Info<'_>, entry: &MergeEntryView, marks: &mut Marks<'_>) {
    for action in entry_actions(entry) {
        let hovered = marks.next_hovered();
        let line = info.link(action.label, hovered);
        let url = queue_action_url(action.action, Some(entry.id.trim()));
        marks.links.push((line, url));
    }
}

/// A failed merge's failing tests and their output, before anything else
/// about it: what to fix is what its agent and the user look for first.
fn failure_first(info: &mut Info<'_>, entry: &MergeEntryView, theme: &Theme) {
    if entry.state != MergeStateView::Failed {
        return;
    }
    for (at, test) in entry.failing_tests.iter().enumerate() {
        let label = if at == 0 { "Failing" } else { "" };
        info.fact(label, test, Value::Plain);
    }
    if let Some(excerpt) = entry.failure_excerpt.as_deref() {
        // Kept as printed, spaces and all: a snapshot diff reads by its
        // columns. Cut to the column, not wrapped.
        let room = info.indented_width();
        let style = Style::default().fg(theme.colors.muted);
        let lines = excerpt
            .lines()
            .filter(|line| !line.trim().is_empty())
            .take(EXCERPT_LINES)
            .map(|line| Line::styled(truncate_line(line, room), style));
        info.indented(lines);
    }
}

/// A running entry's step and progress, a waiting one's place in line
/// ([`super::progress`]); the document redraws while they move.
fn live_facts(
    info: &mut Info<'_>,
    queue: Option<&MergeQueueView>,
    entry: &MergeEntryView,
    marks: &mut Marks<'_>,
) {
    let step = entry.step.as_ref().map(|step| step.label.trim());
    if let Some(step) =
        step.filter(|step| entry.state == MergeStateView::Running && !step.is_empty())
    {
        info.fact("Step", step, Value::Plain);
    }
    let Some(queue) = queue else {
        return;
    };
    let now = marks.look.now;
    if let Some(progress) = progress_text(queue, entry, &now, usize::MAX) {
        info.fact("Progress", &progress, Value::Plain);
        marks.due_in(LIVE_DUE);
    }
    if let Some((line, moves)) = line_text(queue, entry, &now) {
        info.fact("In line", &line, Value::Plain);
        if moves {
            marks.due_in(LIVE_DUE);
        }
    }
}

/// The `Agent` fact: a link to the agent that pushed the entry when the
/// app can open it, plain text otherwise.
fn agent_fact(info: &mut Info<'_>, agent: &str, marks: &mut Marks<'_>) {
    let Some(id) = marks.look.agents.and_then(|ids| ids.get(agent)) else {
        info.fact("Agent", agent, Value::Plain);
        return;
    };
    let hovered = marks.next_hovered();
    let line = info.agent_link_fact("Agent", agent, hovered);
    marks.links.push((line, format!("{AGENT_LINK_SCHEME}{id}")));
}

/// An entry's facts under its branch: who pushed it, when it was queued,
/// started and finished, its attempts when it ran more than once, what
/// the target moved to, the other work that changes the same files, and
/// what happened. None of it is colored.
fn entry_facts(info: &mut Info<'_>, entry: &MergeEntryView, marks: &mut Marks<'_>) {
    if let Some(agent) = entry.agent.as_deref().filter(|agent| !agent.is_empty()) {
        agent_fact(info, agent, marks);
    }
    if entry.found_on_github {
        info.fact("Found", "on GitHub", Value::Quiet);
    }
    time_fact(info, "Queued", &entry.queued_at, marks);
    if let Some(started) = entry.started_at.as_deref() {
        time_fact(info, "Started", started, marks);
    }
    if let Some(finished) = entry.finished_at.as_deref() {
        time_fact(info, "Finished", finished, marks);
    }
    if entry.attempts > 1 {
        info.fact("Attempts", &entry.attempts.to_string(), Value::Plain);
    }
    if let Some(merged) = entry.merged.as_deref().filter(|sha| !sha.is_empty()) {
        info.fact("Merged", merged, Value::Quiet);
    }
    if let Some(pr) = entry.pr.as_deref().filter(|pr| !pr.trim().is_empty()) {
        let hovered = marks.next_hovered();
        let line = info.link_fact("PR", &pr_label(pr), hovered);
        marks.links.push((line, pr.trim().to_string()));
    }
    for (at, overlap) in entry.overlaps.iter().enumerate() {
        let label = if at == 0 { "Overlaps" } else { "" };
        info.fact(label, overlap, Value::Plain);
    }
    if let Some(detail) = entry.detail.as_deref().filter(|d| !d.trim().is_empty()) {
        info.text(detail, Value::Quiet);
    }
}

/// How a PR's address reads: `#12` for `.../pull/12`, else the address
/// itself.
pub(super) fn pr_label(url: &str) -> String {
    let url = url.trim().trim_end_matches('/');
    let number = url
        .rsplit_once("/pull/")
        .map(|(_, number)| number)
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    number.map_or_else(|| url.to_string(), |number| format!("#{number}"))
}

/// The dot of a merge's state: landed `Ok`, failed `Failed`, running
/// `Busy`, so it stands apart from a landed one, waiting `Waiting`, and
/// superseded by a later merge `Off`: history, not a failure.
pub(super) const fn state_dot(state: MergeStateView) -> StatusDot {
    match state {
        MergeStateView::Merged => StatusDot::Ok,
        MergeStateView::Failed => StatusDot::Failed,
        MergeStateView::Running => StatusDot::Busy,
        MergeStateView::Queued => StatusDot::Waiting,
        MergeStateView::Superseded => StatusDot::Off,
    }
}

/// A time fact: `Queued  5 h ago`, or the time in full while the pointer
/// is on it. Its line goes in `marks`, and when it next reads
/// differently. A time that does not parse is shown as sent, cut to its
/// minutes.
fn time_fact(info: &mut Info<'_>, label: &str, at: &str, marks: &mut Marks<'_>) {
    let index = marks.times.len();
    marks.times.push(info.line_count());
    let Some(time) = parse_time(at) else {
        let sent = at.trim().chars().take(16).collect::<String>();
        info.fact(label, &sent.replace('T', " "), Value::Plain);
        return;
    };
    let now = marks.look.now;
    if let Some(next) = relative_time_changes(&time, &now) {
        marks.due_in(next);
    }
    let text = if marks.look.hovered_time == Some(index) {
        exact_time(&time)
    } else {
        relative_time(&time, &now)
    };
    info.fact(label, &text, Value::Plain);
}
