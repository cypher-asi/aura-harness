//! The merge runner's panel over the chat ([`crate::app::RunnerPanel`]):
//! where the channel's repo's runner works and what it does now, what
//! happened lately, then each run it shows (the newest finished ones,
//! then those running) with its steps and whole output. The newest is
//! at the bottom, where the panel follows it:
//!
//! ```text
//! MERGE RUNNER
//!   Merges are tested and land on the cloud runner aura-queue-8ca3.
//!   Now       q830 live-queue-tab-rus271 · test · since 19:23
//!   Waiting   2: q831 fix-parser, q832 readme
//!   Heard     40 s ago
//!
//! RECENT
//!   19:01  q830 queued: live-queue-tab-rus271 by RUS271
//!   19:20  q829 landed 9f8e7d6
//!
//! ◐ q830 live-queue-tab-rus271  #424 · RUS271 · aura-queue-8ca3
//!   LIVE  8 min · ~4 min left
//!     … (the run's steps, as the QUEUE tab shows them)
//!   OUTPUT  full log /work/logs/q830-1.log
//!     running 2115 tests
//!     test parser::tests::nested ... ok
//! ```
//!
//! A finished run shows its last [`FINISHED_LINES`] lines; a running
//! one its newest [`RUNNING_LINES`] of the [`crate::events::RUN_LINES`]
//! held. Lines left out are counted, with where the full log is. Output
//! lines wrap at words and paths, each under its own text.

mod recent;

use super::channel_queue::{live_section, state_dot, title};
use super::header::HeaderInfo;
use super::run_output::{shown_text, styled, OutputLook};
use crate::app::RunnerPanel;
use crate::components::{Info, Value};
use crate::events::{
    pr_number, MergeEntryView, MergeQueueView, MergeStateView, ProgrammedAgent, RunOutputView,
};
use crate::{App, Theme};
use ratatui::text::Line;

/// Lines of a finished run's output the panel shows.
pub(crate) const FINISHED_LINES: usize = 40;
/// Lines of a running run's output the panel shows: it lays out every
/// run it shows whole each frame, so it keeps to fewer than a run holds.
const RUNNING_LINES: usize = 5_000;
/// Finished runs the panel shows, newest last; the hub sends the
/// output of as many.
const FINISHED_RUNS: usize = 3;
/// Merges named on the `Waiting` line.
const WAITING_NAMED: usize = 3;

/// The chat panel's header over the panel: its name, and the channel.
pub(super) fn runner_header(
    app: &App,
    panel: &RunnerPanel,
    theme: &Theme,
) -> (String, Option<HeaderInfo>) {
    let slug = app
        .open_channel()
        .filter(|channel| channel.id == panel.channel_id)
        .map(|channel| format!(" · #{}", channel.slug))
        .unwrap_or_default();
    let runner = ProgrammedAgent::MergeLeader;
    let code = app
        .programmed_instance_in(runner, &panel.channel_id)
        .map_or(runner.preferred_abbreviation(), |instance| {
            instance.code.as_str()
        });
    let info = HeaderInfo {
        text: format!("{code} · programmed{slug}").to_uppercase(),
        short: code.to_string(),
        color: theme.colors.muted,
    };
    ("MERGE LEADER".to_string(), Some(info))
}

/// The panel's lines, `width` columns wide, and the line its focused
/// run's block starts on, when it shows that run.
pub(super) fn runner_lines(
    app: &App,
    panel: &RunnerPanel,
    width: u16,
    theme: &Theme,
) -> (Vec<Line<'static>>, Option<usize>) {
    let now = chrono::Utc::now().timestamp();
    let mut info = Info::new(usize::from(width), theme);
    let Some(queue) = app.channel_queue(&panel.channel_id) else {
        info.section("MERGE LEADER", None);
        info.text(
            "This channel's project has no merge queue yet.",
            Value::Quiet,
        );
        return (info.into_lines(), None);
    };
    now_section(&mut info, queue, now);
    recent::recent_section(&mut info, queue);
    let logs = app.runner_logs(&panel.channel_id);
    let mut focus = None;
    for entry in shown_runs(queue) {
        if panel.focus.as_deref() == Some(entry.id.as_str()) {
            focus = Some(info.line_count());
        }
        let output = logs.and_then(|logs| logs.run(&entry.id));
        run_block(&mut info, (queue, entry), output, theme, now);
    }
    (info.into_lines(), focus)
}

/// Where the runner works, what it does now, what waits, and when it
/// was last heard from.
fn now_section(info: &mut Info<'_>, queue: &MergeQueueView, now: i64) {
    info.section("MERGE LEADER", None);
    let place = queue
        .runner
        .as_deref()
        .unwrap_or("Merges are tested and land on this computer.");
    info.text(place, Value::Plain);
    if let Some(broken) = queue.broken.as_deref() {
        info.fact("Held", broken, Value::Error);
    } else if let Some(paused) = queue.paused.as_deref() {
        info.fact("Held", paused, Value::Flag);
    }
    let running = queue.running();
    if running.is_empty() {
        info.fact("Now", "nothing under test", Value::Quiet);
    }
    for entry in running {
        info.fact("Now", &now_text(queue, entry), Value::Plain);
    }
    let waiting: Vec<&MergeEntryView> = queue
        .entries
        .iter()
        .filter(|entry| entry.state == MergeStateView::Queued)
        .collect();
    if !waiting.is_empty() {
        let named: Vec<String> = (waiting.iter().rev().take(WAITING_NAMED))
            .map(|entry| format!("{} {}", entry.id, title(entry)))
            .collect();
        let more = waiting.len().saturating_sub(WAITING_NAMED);
        let more = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        let text = format!("{}: {}{more}", waiting.len(), named.join(", "));
        info.fact("Waiting", &text, Value::Plain);
    }
    if let Some(heard) = queue.runner_heard {
        let ago = super::channel_queue::in_flight::span(now - heard);
        info.fact("Heard", &format!("{ago} ago"), Value::Quiet);
    }
}

/// A running merge on the `Now` line: `q830 queue-tab · test · since 19:23`.
fn now_text(queue: &MergeQueueView, entry: &MergeEntryView) -> String {
    let mut text = format!("{} {}", entry.id, title(entry));
    let step = queue
        .live_of(&entry.id)
        .and_then(|live| live.open_stage())
        .map(|stage| stage.stage.clone());
    if let Some(step) = step {
        text.push_str(&format!(" · {step}"));
    }
    if let Some(at) = entry.started_at.as_deref().and_then(recent::clock) {
        text.push_str(&format!(" · since {at}"));
    }
    text
}

/// The runs the panel shows, oldest first: the newest finished ones
/// that ran, then every running one.
fn shown_runs(queue: &MergeQueueView) -> Vec<&MergeEntryView> {
    let mut finished: Vec<&MergeEntryView> = queue
        .entries
        .iter()
        .filter(|entry| entry.finished_at.is_some() && entry.started_at.is_some())
        .collect();
    finished.sort_by(|a, b| b.finished_at.cmp(&a.finished_at));
    finished.truncate(FINISHED_RUNS);
    finished.reverse();
    finished.extend(queue.running());
    finished
}

/// One run: its heading, its steps while it runs or how it ended, and
/// its output.
fn run_block(
    info: &mut Info<'_>,
    (queue, entry): (&MergeQueueView, &MergeEntryView),
    output: Option<&RunOutputView>,
    theme: &Theme,
    now: i64,
) {
    info.blank();
    let pr = entry
        .pr
        .as_deref()
        .and_then(pr_number)
        .map(|n| format!("#{n}"));
    let note: Vec<&str> = [
        pr.as_deref(),
        entry.agent.as_deref(),
        entry.tested_on.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect();
    let heading = format!("{} {}", entry.id, title(entry));
    info.marked_section(state_dot(entry.state), &heading, Some(&note.join(" · ")));
    let running = entry.state == MergeStateView::Running;
    match queue.live_of(&entry.id) {
        Some(live) if running => live_section(info, live, entry.waiting.as_deref(), theme, now),
        _ => {
            if let Some((text, kind)) = recent::ending(entry) {
                info.text(&text, kind);
            }
        }
    }
    output_lines(info, output, running, theme);
}

/// A run's output under its `OUTPUT` heading, with how much is left out
/// and where the full log is: a running run's newest [`RUNNING_LINES`],
/// a finished one's last [`FINISHED_LINES`].
pub(super) fn output_lines(
    info: &mut Info<'_>,
    output: Option<&RunOutputView>,
    running: bool,
    theme: &Theme,
) {
    let most = if running {
        RUNNING_LINES
    } else {
        FINISHED_LINES
    };
    let (Some(run), Some(from)) = (output, output_heading(info, output, running, most)) else {
        return;
    };
    let look = OutputLook::of(theme);
    let lines = (run.shown().skip(from)).map(|line| Line::from(styled(&shown_text(&line), look)));
    info.indented(lines.collect::<Vec<_>>());
}

/// A run's `OUTPUT` heading for its last `most` lines at most, with how
/// many are left out and where the full log is. Returns the run's first
/// line to show under it; `None` when it has no output.
pub(crate) fn output_heading(
    info: &mut Info<'_>,
    output: Option<&RunOutputView>,
    running: bool,
    most: usize,
) -> Option<usize> {
    let Some(run) = output.filter(|run| !run.is_empty()) else {
        let said = if running {
            "No output yet."
        } else {
            "No output kept."
        };
        info.section("OUTPUT", Some(said));
        return None;
    };
    let from = run.len().saturating_sub(most);
    let left_out = run.dropped + from;
    let full = run.path.as_deref().map(|path| format!("full log {path}"));
    let note = match (left_out, run.cut) {
        (0, false) => full,
        (n, cut) => {
            let more = if cut { " and more" } else { "" };
            let earlier = format!("{n} earlier lines{more}");
            Some(full.map_or(earlier.clone(), |full| format!("{earlier} · {full}")))
        }
    };
    info.section("OUTPUT", note.as_deref());
    Some(from)
}
