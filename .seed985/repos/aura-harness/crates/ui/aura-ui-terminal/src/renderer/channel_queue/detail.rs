//! An entry of QUEUE in full, for the panel over the chat a click on its
//! row opens (`renderer::detail::merge_entry`): every fact the rows leave
//! out, so nothing about it is lost.
//!
//! ```text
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
//!
//! OUTPUT  full log /work/logs/q4-2.log
//!   running 2115 tests
//! ```
//!
//! A broken target's `BROKEN` comes first, then the entry: its state and
//! sha, its branch (as pushed, never linked: a name can be reused), the
//! tests that failed it and their output right under its branch, its run
//! as it happens, then its facts and what can be done to it, each action
//! a small button (see `buttons`), and last its run's output when the
//! session sent it. No blank row follows a section. The pointer on a time
//! shows it in full; on the agent it is the chat's agent link.

use super::buttons::{add_button, label};
use super::{broken_section, Marks, QueueDoc, QueueLook};
use crate::app::agent_links::AGENT_LINK_SCHEME;
use crate::app::entry_actions;
use crate::components::{
    exact_time, parse_time, relative_time, relative_time_changes, truncate_line, Info, StatusDot,
    Value,
};
use crate::events::{
    queue_action_url, MergeEntryView, MergeQueueView, MergeStateView, RunOutputView,
};
use crate::renderer::merge_runner::{output_heading, FINISHED_LINES};
use crate::Theme;
use ratatui::style::Style;
use ratatui::text::Line;

/// Most lines of a failure's output the detail shows.
const EXCERPT_LINES: usize = 24;

/// `entry` of `queue` in full, `width` columns wide: BROKEN, the entry,
/// then the heading of `output`, its run's. The run's lines are not in
/// it: the panel draws those straight from the run, from the line
/// [`QueueDoc::output_from`] says.
pub(super) fn detail_doc(
    (queue, entry): (Option<&MergeQueueView>, &MergeEntryView),
    output: Option<&RunOutputView>,
    width: usize,
    theme: &Theme,
    look: QueueLook<'_>,
) -> QueueDoc {
    let mut marks = Marks::new(look, theme);
    let mut info = Info::new(width, theme).wrap_values().list_headings();
    if let Some(queue) = queue {
        broken_section(&mut info, queue);
    }
    entry_lines(&mut info, queue, entry, theme, &mut marks);
    let mut output_from = None;
    if output.is_some() || entry.started_at.is_some() {
        let running = entry.state == MergeStateView::Running;
        // A running merge shows all the panel holds; a finished one its
        // last lines, as the runner panel does.
        let most = if running { usize::MAX } else { FINISHED_LINES };
        output_from = output_heading(&mut info, output, running, most);
    }
    QueueDoc {
        output_from,
        ..marks.into_doc(info.into_parts())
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
    // The branch is the name it was pushed under: history, shown as is
    // and never linked, since a branch name can be renamed or reused.
    if !branch.is_empty() {
        info.item(branch, None);
    }
    let page = queue.and_then(|queue| queue.entry_page(entry));
    failure_first(info, entry, theme);
    live_first(info, queue, entry, theme, marks);
    entry_facts(info, entry, page, marks);
    where_facts(info, queue, entry, marks);
    action_lines(info, entry, marks);
}

/// Where `entry` is tested and, while it runs, when its run and the
/// cloud runner were last heard from.
fn where_facts(
    info: &mut Info<'_>,
    queue: Option<&MergeQueueView>,
    entry: &MergeEntryView,
    marks: &mut Marks<'_>,
) {
    if let Some(on) = entry.tested_on.as_deref().filter(|on| !on.is_empty()) {
        info.fact("Where", on, Value::Plain);
    }
    if entry.state != MergeStateView::Running {
        return;
    }
    let now = marks.look.now.timestamp();
    let heard = queue
        .and_then(|queue| queue.live_of(&entry.id))
        .and_then(|live| live.heard.or(live.started));
    if let Some(heard) = heard {
        info.fact("Heard", &ago(now - heard), Value::Plain);
    }
    let runner = queue.and_then(|queue| queue.runner_heard);
    if let Some(runner) = runner.filter(|_| entry.tested_on.as_deref() != Some(THIS_COMPUTER)) {
        info.fact(
            "Runner",
            &format!("seen {}", ago(now - runner)),
            Value::Quiet,
        );
    }
}

/// Where a merge the hub tests itself is tested, as the session says.
const THIS_COMPUTER: &str = "this computer";

/// `secs` ago as people say it: `just now`, `40 s ago`, `4 min ago`.
fn ago(secs: i64) -> String {
    match secs.max(0) {
        0..=4 => "just now".to_string(),
        secs @ 5..=59 => format!("{secs} s ago"),
        secs => format!("{} ago", super::in_flight::span(secs)),
    }
}

/// A waiting or running merge's run as it happens, before its facts
/// ([`super::feed`]); the tab redraws every second while it runs.
fn live_first(
    info: &mut Info<'_>,
    queue: Option<&MergeQueueView>,
    entry: &MergeEntryView,
    theme: &Theme,
    marks: &mut Marks<'_>,
) {
    let live = queue.and_then(|queue| queue.live.iter().find(|live| live.id == entry.id));
    let Some(live) = live else {
        return;
    };
    let now = marks.look.now.timestamp();
    super::feed::live_section(info, live, entry.waiting.as_deref(), theme, now);
    if live.running {
        marks.due_in(std::time::Duration::from_secs(1));
    }
}

/// What can be done to `entry` by hand, each a button of its own line
/// (`aura-queue:` links, which the tab sends as actions, not pages).
fn action_lines(info: &mut Info<'_>, entry: &MergeEntryView, marks: &mut Marks<'_>) {
    for action in entry_actions(entry) {
        let url = queue_action_url(action.action, Some(entry.id.trim()));
        add_button(info, marks, (label(action.label), url));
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

/// The `Agent` fact: the code of the agent that pushed `entry`, as the
/// list shows it ([`super::agents::owner_of`]), a link to the agent when
/// the app can open it, plain otherwise. None for an entry that names no
/// agent.
pub(super) fn agent_fact(info: &mut Info<'_>, entry: &MergeEntryView, marks: &mut Marks<'_>) {
    let agents = marks.look.agents;
    let Some((shown, id)) = super::agents::owner_of(agents, entry) else {
        return;
    };
    let Some(id) = id else {
        info.fact("Agent", shown, Value::Plain);
        return;
    };
    let hovered = marks.next_hovered();
    let line = info.agent_link_fact("Agent", shown, hovered);
    marks.links.push((line, format!("{AGENT_LINK_SCHEME}{id}")));
}

/// An entry's facts under its branch: who pushed it, where it was found,
/// the commit it merges, when it was queued,
/// started and finished, its attempts when it ran more than once, what
/// the target moved to, the other work that changes the same files, and
/// what happened. None of it is colored.
fn entry_facts(
    info: &mut Info<'_>,
    entry: &MergeEntryView,
    page: Option<String>,
    marks: &mut Marks<'_>,
) {
    agent_fact(info, entry, marks);
    if entry.found_on_github {
        info.fact("Found", "on GitHub", Value::Quiet);
    }
    if !entry.head.trim().is_empty() {
        info.fact("Pushed", entry.head.trim(), Value::Quiet);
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
        info.fact("Landed", merged, Value::Quiet);
    }
    match github_fact(entry, page.as_deref()) {
        Some((label, text, true)) => {
            let line = info.link_fact(label, &text, marks.next_hovered());
            marks.links.extend(page.map(|page| (line, page)));
        }
        Some((label, text, false)) => info.fact(label, &text, Value::Quiet),
        None => {}
    }
    for (at, overlap) in entry.overlaps.iter().enumerate() {
        let label = if at == 0 { "Overlaps" } else { "" };
        info.fact(label, overlap, Value::Plain);
    }
    if let Some(detail) = entry.detail.as_deref().filter(|d| !d.trim().is_empty()) {
        info.text(detail, Value::Quiet);
    }
}

/// The start of [`MergeQueueView::entry_page`]'s request for a PR.
pub(super) const PR_PAGE: &str = "aura-github:pr:";

/// What a finished entry with no verified GitHub object says.
pub(super) const NO_LINK: &str =
    "no verified link (renamed, moved or recorded before links were tied to it)";

/// The number of the PR `entry` recorded, as `#12`, read from its
/// recorded page for display only: it is never opened.
pub(super) fn recorded_pr(entry: &MergeEntryView) -> Option<String> {
    let url = entry.pr.as_deref()?.trim().trim_end_matches('/');
    let (_, number) = url.rsplit_once("/pull/")?;
    (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())).then(|| format!("#{number}"))
}

/// The GitHub fact of `entry` given `page`, its verified request: its
/// label, its text and whether it links. A recorded PR keeps its number
/// either way; one that can't be verified says so, as does a finished
/// entry with nothing to open.
pub(super) fn github_fact(
    entry: &MergeEntryView,
    page: Option<&str>,
) -> Option<(&'static str, String, bool)> {
    let pr_page = page.is_some_and(|page| page.starts_with(PR_PAGE));
    match (recorded_pr(entry), page) {
        (Some(number), _) if pr_page => Some(("PR", number, true)),
        (Some(number), _) => Some(("PR", format!("{number}, {NO_LINK}"), false)),
        (None, Some(_)) if pr_page => Some(("PR", "on GitHub".to_string(), true)),
        (None, Some(_)) => Some(("Commit", "on GitHub".to_string(), true)),
        (None, None) if is_finished(entry) => Some(("GitHub", NO_LINK.to_string(), false)),
        (None, None) => None,
    }
}

fn is_finished(entry: &MergeEntryView) -> bool {
    matches!(
        entry.state,
        MergeStateView::Merged | MergeStateView::Failed | MergeStateView::Superseded
    )
}

/// The dot of a merge's state: landed `Ok`, failed `Failed`, running
/// `Busy`, so it stands apart from a landed one, waiting `Waiting`, and
/// superseded by a later merge `Off`: history, not a failure.
pub(in crate::renderer) const fn state_dot(state: MergeStateView) -> StatusDot {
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
pub(super) fn time_fact(info: &mut Info<'_>, label: &str, at: &str, marks: &mut Marks<'_>) {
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
