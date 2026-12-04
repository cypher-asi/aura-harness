//! A QUEUE entry's details for the modal a click on its branch opens
//! (`renderer::modals::merge_entry`): every fact of it as wrapped text,
//! none cut, then its buttons.
//!
//! ```text
//! ● FAILED  q1023
//!   Branch    aura/queue-list-right-click-actions-agent-rus387
//!   Agent     RUS387
//!   Queued    12 minutes ago
//!   Started   9 minutes ago
//!   Finished  2 minutes ago
//!   Runner    aura-queue-1a2b
//!   PR        #542
//!   Reason    cargo test failed: parser::escapes
//!   Failing   parser::escapes
//!   ---- parser::escapes stdout ----
//!   ↗ Open PR
//! ```
//!
//! The agent's code is the chat's agent link. The arrow opens the PR,
//! else the branch on GitHub, and is left out with neither; a running
//! entry has Live run, which opens its live run in the entry panel over
//! the chat.

use super::buttons::add_button;
use super::detail::{agent_fact, pr_label, state_dot, time_fact};
use super::{Marks, QueueDoc, QueueLook};
use crate::app::LIVE_RUN_SCHEME;
use crate::components::{ButtonContent, Info, Value};
use crate::events::{MergeEntryView, MergeQueueView, MergeStateView};
use crate::{Icon, Theme};

/// Most lines of a failure's output the modal shows, each wrapped.
const EXCERPT_LINES: usize = 40;

/// `entry` of `queue` for the modal, `width` columns wide.
pub(in crate::renderer) fn modal_doc(
    (queue, entry): (&MergeQueueView, &MergeEntryView),
    width: usize,
    theme: &Theme,
    look: QueueLook<'_>,
) -> QueueDoc {
    let mut marks = Marks::new(look, theme);
    let mut info = Info::new(width, theme).wrap_values().list_headings();
    let id = entry.id.trim();
    info.marked_section(state_dot(entry.state), entry.state.label(), Some(id));
    who_and_when(&mut info, entry, &mut marks);
    run_facts(&mut info, queue, entry);
    failure_facts(&mut info, entry);
    buttons(&mut info, queue, entry, &mut marks);
    marks.into_doc(info.into_parts())
}

/// The branch in full, the agent, the id, and when it was queued,
/// started and finished.
fn who_and_when(info: &mut Info<'_>, entry: &MergeEntryView, marks: &mut Marks<'_>) {
    let branch = entry.branch.trim();
    if !branch.is_empty() {
        info.fact("Branch", branch, Value::Plain);
    }
    if let Some(agent) = entry.agent.as_deref().filter(|a| !a.trim().is_empty()) {
        agent_fact(info, agent.trim(), marks);
    }
    info.fact("Entry", entry.id.trim(), Value::Plain);
    time_fact(info, "Queued", &entry.queued_at, marks);
    if let Some(started) = entry.started_at.as_deref() {
        time_fact(info, "Started", started, marks);
    }
    if let Some(finished) = entry.finished_at.as_deref() {
        time_fact(info, "Finished", finished, marks);
    }
}

/// Where it runs, its PR, the commit it became, its batch and what it
/// waits behind.
fn run_facts(info: &mut Info<'_>, queue: &MergeQueueView, entry: &MergeEntryView) {
    if let Some(on) = entry
        .tested_on
        .as_deref()
        .filter(|on| !on.trim().is_empty())
    {
        info.fact("Runner", on.trim(), Value::Plain);
    }
    if let Some(pr) = entry.pr.as_deref().filter(|pr| !pr.trim().is_empty()) {
        info.fact("PR", &pr_label(pr), Value::Plain);
    }
    if let Some(merged) = entry.merged.as_deref().filter(|sha| !sha.trim().is_empty()) {
        info.fact("Landed", merged.trim(), Value::Plain);
    }
    if !entry.head.trim().is_empty() {
        info.fact("Pushed", entry.head.trim(), Value::Quiet);
    }
    let batch = queue.running().len();
    if entry.state == MergeStateView::Running && batch > 1 {
        info.fact("Batch", &format!("in a batch of {batch}"), Value::Plain);
    }
    if entry.attempts > 1 {
        info.fact("Attempts", &entry.attempts.to_string(), Value::Plain);
    }
    if let Some(waiting) = entry.waiting.as_deref().filter(|w| !w.trim().is_empty()) {
        info.fact("Waits", waiting.trim(), Value::Plain);
    }
}

/// Why it stopped (or what happened to it), the tests that failed it and
/// their output, every line wrapped.
fn failure_facts(info: &mut Info<'_>, entry: &MergeEntryView) {
    let failed = entry.state == MergeStateView::Failed;
    if let Some(detail) = entry.detail.as_deref().filter(|d| !d.trim().is_empty()) {
        let label = if failed { "Reason" } else { "Note" };
        info.fact(label, detail.trim(), Value::Plain);
    }
    if !failed {
        return;
    }
    for (at, test) in entry.failing_tests.iter().enumerate() {
        let label = if at == 0 { "Failing" } else { "" };
        info.fact(label, test, Value::Plain);
    }
    let excerpt = entry.failure_excerpt.as_deref().unwrap_or_default();
    let lines = excerpt.lines().filter(|line| !line.trim().is_empty());
    for line in lines.take(EXCERPT_LINES) {
        info.text(line.trim_end(), Value::Quiet);
    }
}

/// The arrow to its PR or branch on GitHub, and a running entry's Live
/// run, each a button of its own line.
fn buttons(
    info: &mut Info<'_>,
    queue: &MergeQueueView,
    entry: &MergeEntryView,
    marks: &mut Marks<'_>,
) {
    if let Some(url) = queue.entry_page(entry) {
        let has_pr = entry.pr.as_deref().is_some_and(|pr| !pr.trim().is_empty());
        let label = if has_pr { "Open PR" } else { "Open branch" };
        let content = ButtonContent::IconLabel(Icon::Launch, label.to_string());
        add_button(info, marks, (content, url));
    }
    if entry.state == MergeStateView::Running {
        let url = format!("{LIVE_RUN_SCHEME}{}", entry.id.trim());
        add_button(info, marks, (super::buttons::label("Live run"), url));
    }
}
