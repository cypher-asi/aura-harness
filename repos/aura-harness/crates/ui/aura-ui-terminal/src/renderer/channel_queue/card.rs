//! What a merge's hover card says (`renderer::merge_card`), line by line,
//! as the member card lays out a member's:
//!
//! ```text
//! q1383 retry-completed-member-cleanup-rus655
//! ● landed 2 minutes ago
//!
//! Todos · 2
//! ✓ Retry archive of finished members    RUS655
//! ◐ Guide routine verification           RUS655
//!
//! Commits · 12
//! 39b3d424 Retry archive of finished members…
//! 40144964 Keep untracked plan files distinct…
//! +10 more
//!
//! PR       #844
//! Branch   aura/retry-completed-member-cleanup-rus655
//! Owner    RUS655 ☁
//! Queued   20 minutes ago
//! Tested   waited 4 min · ran 9 min
//! Landed   2 minutes ago
//! Merge    c9827ec7
//! Runner   aura-queue-8ca31cee
//! ```
//!
//! The todos and commits' text is prose, on the content face; the rest
//! is data on the terminal face, its facts' labels muted and padded to
//! one column. A failed merge says why (`Reason`, its first failing test
//! else what happened); a waiting one what it waits for. Without linked
//! todos or recorded commits the card says so in `muted`. The owner's
//! code is followed by the MEMBERS list's cloud, in `muted`, when it
//! shipped the merge from a cloud machine (`MergeEntryView::shipped_from`:
//! where it ran then, not where it is now); a merge shipped from this
//! computer, or with no record of where, has none. The todos' codes name
//! who did each todo, not who shipped, and carry no cloud.

use super::detail::recorded_pr;
use super::rows::{row_dot, title};
use super::timing::state_text;
use crate::app::DeliveredTodo;
use crate::components::{chat_content, parse_time, relative_time, truncate_line};
use crate::events::{MergeEntryView, MergeStateView, TodoState};
use crate::host::PlacementView;
use crate::member_card::FACT_LABEL_COLUMNS;
use crate::renderer::plans::{marker, marker_color};
use crate::renderer::text::display_width;
use crate::Theme;
use chrono::{DateTime, Local};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

/// Most todos listed; the rest are counted.
const SHOWN_TODOS: usize = 6;
/// Most commits listed; the rest are counted.
const SHOWN_COMMITS: usize = 5;

/// What a merge's card is made of.
pub(in crate::renderer) struct MergeCard<'a> {
    pub entry: &'a MergeEntryView,
    /// The todos it delivers ([`crate::App::merge_card_todos`])
    pub todos: &'a [DeliveredTodo],
    /// The code of the agent that pushed it, as QUEUE shows it
    pub owner: Option<&'a str>,
    /// How many merges run now: more than one is a batch
    pub running: usize,
    pub now: DateTime<Local>,
    /// Whether the front end draws icons itself ([`crate::App::host_icons`])
    pub host_icons: bool,
}

/// The label of the fact that names who shipped the merge.
const OWNER: &str = "Owner";

/// Every line of `card`, `width` columns at most: the heading, the
/// todos, the commits and the facts, a blank line between each.
pub(in crate::renderer) fn card_lines(
    card: &MergeCard<'_>,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = heading(card, width, theme);
    lines.push(Line::default());
    lines.extend(todo_lines(card.todos, width, theme));
    lines.push(Line::default());
    lines.extend(commit_lines(card.entry, width, theme));
    lines.push(Line::default());
    let cloud = shipper_cloud(card);
    lines.extend(facts(card).into_iter().map(|(label, value)| {
        let mark = cloud.as_deref().filter(|_| label == OWNER);
        fact_line((label, &value, mark), width, theme)
    }));
    lines
}

/// The cloud after the owner's code: the MEMBERS list's, when the merge
/// was shipped from a cloud machine.
fn shipper_cloud(card: &MergeCard<'_>) -> Option<String> {
    (card.entry.shipped_from == Some(PlacementView::Cloud))
        .then(|| PlacementView::Cloud.mark(card.host_icons))
}

fn muted(theme: &Theme) -> Style {
    Style::default().fg(theme.colors.muted)
}

/// `q1383 retry-completed-member-cleanup-rus655`, the id muted, then
/// `● landed 2 minutes ago`: the row's dot and what row 3 says of it.
fn heading(card: &MergeCard<'_>, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let entry = card.entry;
    let text = Style::default().fg(theme.colors.text);
    let id = entry.id.trim();
    let mut first = Vec::new();
    if !id.is_empty() {
        first.push(Span::styled(truncate_line(id, width), muted(theme)));
        first.push(Span::raw(" "));
    }
    let room = width.saturating_sub(display_width(id) + 1);
    first.push(Span::styled(truncate_line(title(entry), room), text));
    let dot = row_dot(entry);
    let (said, _) = state_text(entry, card.running, &card.now);
    let said = said
        .strip_prefix(&format!("{id} · "))
        .map_or_else(|| said.clone(), str::to_string);
    let state = vec![
        Span::styled(dot.glyph(), Style::default().fg(dot.color(theme))),
        Span::raw(" "),
        Span::styled(truncate_line(&said, width.saturating_sub(2)), text),
    ];
    vec![Line::from(first), Line::from(state)]
}

/// `Todos · 2` in `muted`, then each todo's marker, its text on the
/// content face and the member's code at the right end; `+N more` for
/// those left out. Without any, `No linked todos` alone.
fn todo_lines(todos: &[DeliveredTodo], width: usize, theme: &Theme) -> Vec<Line<'static>> {
    if todos.is_empty() {
        return vec![Line::from(Span::styled("No linked todos", muted(theme)))];
    }
    let mut lines = vec![Line::from(Span::styled(
        format!("Todos · {}", todos.len()),
        muted(theme),
    ))];
    for todo in todos.iter().take(SHOWN_TODOS) {
        let state = if todo.done {
            TodoState::Completed
        } else {
            TodoState::InProgress
        };
        let by = todo.by.as_deref().map_or(0, |by| display_width(by) + 1);
        let room = width.saturating_sub(display_width(marker(state)) + 1 + by);
        let text = truncate_line(&todo.text, room);
        let gap = room.saturating_sub(display_width(&text));
        let mut spans = vec![
            Span::styled(
                marker(state),
                Style::default().fg(marker_color(state, theme)),
            ),
            Span::raw(" "),
            Span::styled(text, chat_content(theme)),
        ];
        if let Some(by) = todo.by.as_deref() {
            spans.push(Span::raw(" ".repeat(gap + 1)));
            spans.push(Span::styled(by.to_string(), muted(theme)));
        }
        lines.push(Line::from(spans));
    }
    lines.extend(more(todos.len(), SHOWN_TODOS, theme));
    lines
}

/// `Commits · 12` in `muted`, then each commit's short sha, muted, and
/// its subject on the content face; `+N more` for the rest. Without any
/// recorded, `No commits recorded` alone.
fn commit_lines(entry: &MergeEntryView, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let count = entry.commit_count.max(entry.commits.len());
    if count == 0 {
        return vec![Line::from(Span::styled(
            "No commits recorded",
            muted(theme),
        ))];
    }
    let mut lines = vec![Line::from(Span::styled(
        format!("Commits · {count}"),
        muted(theme),
    ))];
    let shown = entry.commits.iter().take(SHOWN_COMMITS);
    for commit in shown {
        let room = width.saturating_sub(display_width(&commit.sha) + 1);
        lines.push(Line::from(vec![
            Span::styled(commit.sha.clone(), muted(theme)),
            Span::raw(" "),
            Span::styled(truncate_line(&commit.subject, room), chat_content(theme)),
        ]));
    }
    lines.extend(more(count, SHOWN_COMMITS.min(entry.commits.len()), theme));
    lines
}

/// `+N more` in `muted` when `all` is past the `shown`.
fn more(all: usize, shown: usize, theme: &Theme) -> Option<Line<'static>> {
    (all > shown).then(|| Line::from(Span::styled(format!("+{} more", all - shown), muted(theme))))
}

/// `Branch   aura/x`: the label in `muted` padded to
/// [`FACT_LABEL_COLUMNS`], the value in `text`, then `mark` in `muted`
/// a column after it, the value cut to leave the mark its room.
fn fact_line(
    (label, value, mark): (&str, &str, Option<&str>),
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let gap = FACT_LABEL_COLUMNS.saturating_sub(display_width(label));
    let marked = mark.map_or(0, |mark| display_width(mark) + 1);
    let room = width.saturating_sub(FACT_LABEL_COLUMNS + marked);
    let mut spans = vec![
        Span::styled(label.to_string(), muted(theme)),
        Span::raw(" ".repeat(gap)),
        Span::styled(
            truncate_line(value, room),
            Style::default().fg(theme.colors.text),
        ),
    ];
    if let Some(mark) = mark {
        spans.push(Span::raw(" "));
        spans.push(Span::styled(mark.to_string(), muted(theme)));
    }
    Line::from(spans)
}

/// The card's facts, each when known: its PR, branch and owner, when it
/// was queued, tested and finished with how long each took, the commit
/// it landed as, where it was tested, and why it failed or what it waits
/// for.
fn facts(card: &MergeCard<'_>) -> Vec<(&'static str, String)> {
    let entry = card.entry;
    let mut facts = Vec::new();
    facts.extend(recorded_pr(entry).map(|pr| ("PR", pr)));
    facts.extend(known(&entry.branch).map(|branch| ("Branch", branch)));
    facts.extend(card.owner.and_then(known).map(|owner| (OWNER, owner)));
    facts.extend(when(Some(&entry.queued_at), card.now).map(|at| ("Queued", at)));
    facts.extend(tested(entry).map(|tested| ("Tested", tested)));
    facts.extend(finished(entry, card.now));
    let merged = entry
        .merged
        .as_deref()
        .filter(|_| entry.state == MergeStateView::Merged);
    facts.extend(merged.and_then(known).map(|sha| ("Merge", sha)));
    facts.extend(
        entry
            .tested_on
            .as_deref()
            .and_then(known)
            .map(|on| ("Runner", on)),
    );
    facts.extend(why(entry));
    facts
}

/// `text` trimmed, when it says anything.
fn known(text: &str) -> Option<String> {
    Some(text.trim())
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// `at` as people say it at `now`, or as sent cut to its minutes when it
/// does not parse.
fn when(at: Option<&str>, now: DateTime<Local>) -> Option<String> {
    let at = at.map(str::trim).filter(|at| !at.is_empty())?;
    Some(parse_time(at).map_or_else(
        || at.chars().take(16).collect::<String>().replace('T', " "),
        |time| relative_time(&time, &now),
    ))
}

/// How long `from` to `to` took: `under a minute`, `4 min`, `1 h 5
/// min`, `3 d`; `None` when either does not parse.
fn took(from: Option<&str>, to: Option<&str>) -> Option<String> {
    let (from, to) = (parse_time(from?)?, parse_time(to?)?);
    let secs = to.signed_duration_since(from).num_seconds().max(0);
    let (days, hours, minutes) = (secs / 86_400, secs % 86_400 / 3600, secs % 3600 / 60);
    Some(match (days, hours, minutes) {
        (0, 0, 0) => "under a minute".to_string(),
        (0, 0, m) => format!("{m} min"),
        (0, h, 0) => format!("{h} h"),
        (0, h, m) => format!("{h} h {m} min"),
        (d, _, _) => format!("{d} d"),
    })
}

/// `waited 4 min · ran 9 min`: how long it waited before its last run
/// started, and how long that run took once it finished; `None` before
/// it ran.
fn tested(entry: &MergeEntryView) -> Option<String> {
    let started = entry.started_at.as_deref()?;
    let waited = took(Some(&entry.queued_at), Some(started)).map(|took| format!("waited {took}"));
    let ran = took(Some(started), entry.finished_at.as_deref()).map(|took| format!("ran {took}"));
    let said: Vec<String> = waited.into_iter().chain(ran).collect();
    (!said.is_empty()).then(|| said.join(" · "))
}

/// When it landed, failed or was superseded, labelled so, with its
/// attempts past the first; `None` while it waits or runs.
fn finished(entry: &MergeEntryView, now: DateTime<Local>) -> Option<(&'static str, String)> {
    let label = match entry.state {
        MergeStateView::Merged => "Landed",
        MergeStateView::Failed => "Failed",
        MergeStateView::Superseded => "Replaced",
        MergeStateView::Queued | MergeStateView::Running => return None,
    };
    let at = when(entry.finished_at.as_deref(), now)?;
    Some(match entry.attempts {
        0 | 1 => (label, at),
        n => (label, format!("{at} · attempt {n}")),
    })
}

/// Why a failed merge stopped (its first failing test, and how many
/// more, else what happened), or what an open one waits for.
fn why(entry: &MergeEntryView) -> Option<(&'static str, String)> {
    let detail = entry.detail.as_deref().and_then(known);
    match entry.state {
        MergeStateView::Failed => {
            let reason = match entry.failing_tests.as_slice() {
                [] => detail,
                [test] => Some(test.clone()),
                [test, rest @ ..] => Some(format!("{test} and {} more", rest.len())),
            };
            reason.map(|reason| ("Reason", reason))
        }
        MergeStateView::Queued | MergeStateView::Running => {
            let waits = entry.waiting.as_deref().and_then(known);
            waits
                .or(detail.filter(|_| entry.parked))
                .map(|waits| ("Waits", waits))
        }
        MergeStateView::Merged | MergeStateView::Superseded => None,
    }
}

#[cfg(test)]
mod tests;
