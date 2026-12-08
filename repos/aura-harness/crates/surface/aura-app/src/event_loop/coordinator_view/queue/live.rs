//! `queue_status`'s `testing.live`: each run under test as the QUEUE tab
//! follows it, so a coordinator can tell a slow run from a stuck one
//! without opening the tab. Per run: where it is tested, its step and
//! what the step said it does, how far along it is against the usual
//! times, its test count, its last feed lines, when it last said
//! anything, how long it has been quiet, what it does meanwhile by the
//! runner's heartbeat (`state`: talking, quiet, working, idle or dead,
//! with its check's processes under `check`) and whether that reads as
//! stuck (`aura_ui::events::RunState`), and for the cloud runner when the
//! runner last answered.

use crate::event_loop::factory::view::tested_on;
use aura_exec_merge_queue::{MergeEntry, MergeStatus, QueuePage};
use aura_ui::events::{CheckView, FeedTone, MergeLiveView, RunState, WaitingView, QUIET_AFTER};
use chrono::{DateTime, TimeZone, Utc};
use serde_json::{json, Value};

/// Feed lines listed per run, the newest.
const LAST_LINES: usize = 5;
/// Characters kept of a feed line.
const LINE_CHARS: usize = 200;

/// Each running entry of `page` with how its run does at `now`, as `live`
/// follows it; `runner_heard` is when the cloud runner last answered.
#[must_use]
pub(crate) fn testing_live(
    page: &QueuePage,
    live: &[MergeLiveView],
    runner_heard: Option<i64>,
    now: DateTime<Utc>,
) -> Vec<Value> {
    page.entries
        .iter()
        .filter(|entry| entry.status == MergeStatus::Running)
        .map(|entry| {
            let view = live.iter().find(|view| view.id == entry.id.as_str());
            run_json(entry, view, runner_heard, now)
        })
        .collect()
}

/// `entry`'s run at `now`, from `view` when the queue follows it.
fn run_json(
    entry: &MergeEntry,
    view: Option<&MergeLiveView>,
    runner_heard: Option<i64>,
    now: DateTime<Utc>,
) -> Value {
    let secs = now.timestamp();
    let progress = view.and_then(|view| view.progress_at(secs));
    let quiet = view.and_then(|view| view.quiet_at(secs));
    let state = view.and_then(|view| view.state_at(secs));
    let pulse = view.and_then(|view| view.pulse.as_ref());
    let step = view.and_then(MergeLiveView::open_stage);
    json!({
        "id": entry.id.to_string(),
        "tested_on": tested_on(entry),
        "step": progress.as_ref().and_then(|p| p.stage.clone()).or_else(|| step.map(|s| s.stage.clone())),
        "step_said": step.and_then(|step| step.said.clone()),
        "status": view.and_then(|view| view.status.clone()),
        "percent": progress.as_ref().map(|p| percent(p.done)),
        "elapsed_minutes": progress.as_ref().map(|p| p.elapsed / 60),
        "minutes_left": progress.as_ref().and_then(|p| p.left).map(|left| (left + 59) / 60),
        "over_usual": progress.as_ref().is_some_and(|p| p.over),
        "tests": view.and_then(|view| view.tests).map(|(done, total)| json!({"done": done, "total": total})),
        "last_lines": view.map(last_lines).unwrap_or_default(),
        "heard_at": view.and_then(|view| view.heard).and_then(rfc3339),
        "quiet_minutes": quiet.filter(|quiet| quiet.secs >= QUIET_AFTER).map(|quiet| quiet.secs / 60),
        "stuck": quiet.is_some_and(|quiet| quiet.stuck),
        "state": state.map(RunState::name),
        "state_said": quiet.map(|quiet| quiet.said(pulse)).or_else(|| state.map(|s| s.name().to_string())),
        "waiting_on": pulse.and_then(|pulse| pulse.waiting.as_ref()).map(|waiting| waiting_json(waiting, secs)),
        "heartbeat_at": pulse.and_then(|pulse| rfc3339(pulse.at)),
        "check": pulse.and_then(|pulse| pulse.check.as_ref()).map(check_json),
        "runner_heard_at": runner_heard.filter(|_| entry.tested_by.is_some()).and_then(rfc3339),
    })
}

/// A running check as its latest heartbeat said: the exact command
/// running, whether its processes live and use CPU, what it compiled and
/// tested, and the tests running now with their minutes, so a hung one
/// stands out.
fn check_json(check: &CheckView) -> Value {
    let running: Vec<Value> = (check.tests_running.iter())
        .map(|test| json!({"name": test.name, "seconds": test.secs}))
        .collect();
    json!({
        "command": check.command,
        "running": check.running,
        "alive": check.alive,
        "processes": check.processes,
        "cpu_seconds": check.cpu_secs,
        "idle_seconds": check.idle_secs,
        "crates_compiled": check.compiled,
        "tests_finished": check.tests_finished,
        "tests_running": running,
    })
}

/// What a run waits on outside it at `now` (Unix seconds), as its
/// latest heartbeat said: a GitHub check by name, a read of the remote,
/// the landing push; since when and for how many minutes.
fn waiting_json(waiting: &WaitingView, now: i64) -> Value {
    json!({
        "what": waiting.what,
        "since": rfc3339(waiting.since),
        "minutes": (now - waiting.since).max(0) / 60,
    })
}

/// `done`, 0 to 1, as a whole percent.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn percent(done: f64) -> u8 {
    (done.clamp(0.0, 1.0) * 100.0).round() as u8
}

/// The newest [`LAST_LINES`] of `view`'s feed, oldest first, each cut to
/// [`LINE_CHARS`]; a line that failed is marked so.
fn last_lines(view: &MergeLiveView) -> Vec<Value> {
    let skip = view.lines.len().saturating_sub(LAST_LINES);
    view.lines
        .iter()
        .skip(skip)
        .map(|line| {
            let text: String = line.text.chars().take(LINE_CHARS).collect();
            match line.tone {
                FeedTone::Bad => json!({"text": text, "failed": true}),
                FeedTone::Plain | FeedTone::Good => json!({"text": text}),
            }
        })
        .collect()
}

/// Unix seconds `at` as RFC 3339.
fn rfc3339(at: i64) -> Option<String> {
    Utc.timestamp_opt(at, 0).single().map(|at| at.to_rfc3339())
}

#[cfg(test)]
mod tests;
