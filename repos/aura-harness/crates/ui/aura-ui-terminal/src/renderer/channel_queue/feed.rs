//! An entry's `LIVE` section in its detail, while it waits or runs: its
//! run as it happens, the way an agent's chat shows its work. Each step
//! is a row with its dot (done, under way, failed, or not yet) and what
//! it does or how long it took, the feed's lines under the step they
//! came in, and what happens right now at the end:
//!
//! ```text
//! LIVE  4 min · ~6 min left
//!   ● merge  under a minute · fetching aura/x and merging it with main
//!       merged with 4fa14ce3
//!   ● build  2 min · build: bash .aura/queue-check.sh build
//!       harness: building
//!   ◐ test   4 min · test: bash .aura/queue-check.sh test
//!       harness: testing with nextest
//!       running 2115 tests
//!     812/2115 tests · compiling aura-app
//!   ○ land
//! ```
//!
//! A waiting entry's section says its place in line and when it should
//! start, or why it waits.

use super::in_flight::span;
use crate::components::{truncate_line, Info, StatusDot, Value};
use crate::events::{CheckView, FeedLineView, FeedTone, MergeLiveView, StageView};
use crate::renderer::run_output::{shown_text, styled, OutputLook};
use crate::Theme;
use ratatui::text::{Line, Span};

/// How much further than its step a feed line starts: under the step's
/// name, past its dot.
const FEED_INDENT: &str = "  ";

/// Add `live`'s section to `info` at `now` (Unix seconds); `waiting` is
/// what the entry waits for, when it says.
pub(in crate::renderer) fn live_section(
    info: &mut Info<'_>,
    live: &MergeLiveView,
    waiting: Option<&str>,
    theme: &Theme,
    now: i64,
) {
    let Some(progress) = live.progress_at(now) else {
        let place = live.place.map(|place| format!("#{place} in line"));
        info.section("LIVE", place.as_deref().or(waiting));
        if let Some(at) = live.starts {
            info.text(
                &format!("starts in ~{}", span((at - now).max(60))),
                Value::Quiet,
            );
        }
        return;
    };
    let ran = span(progress.elapsed);
    let note = match (progress.left, progress.over) {
        (_, true) => format!("{ran} · longer than usual"),
        (Some(left), false) => format!("{ran} · ~{} left", span(left)),
        (None, false) => ran,
    };
    info.section("LIVE", Some(&note));
    if let Some(quiet) = live.quiet_at(now) {
        let kind = if quiet.stuck {
            Value::Error
        } else {
            Value::Flag
        };
        info.text(&sentence(&quiet.said(live.pulse.as_ref())), kind);
    }
    if let Some(check) = live.pulse.as_ref().and_then(|pulse| pulse.check.as_ref()) {
        check_rows(info, check);
    }
    let width = live.stages.iter().map(|s| s.stage.len()).max().unwrap_or(0);
    let look = OutputLook::of(theme);
    for stage in &live.stages {
        stage_row(info, stage, width, theme, now);
        let room = info.indented_width().saturating_sub(FEED_INDENT.len());
        let lines = lines_of(live, stage).map(|line| feed_line(line, room, look));
        info.indented(lines);
    }
    if let Some(now_line) = right_now(live) {
        info.text(&now_line, Value::Quiet);
    }
}

/// Running tests the detail names, the longest running first.
const TESTS_SHOWN: usize = 3;

/// `text` with its first letter capital.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// What the runner's heartbeat says of the check running: the command it
/// runs now, whether its processes live and use CPU, what it compiled and
/// tested, and its longest running tests.
fn check_rows(info: &mut Info<'_>, check: &CheckView) {
    if let Some(running) = &check.running {
        info.fact("Running", running, Value::Quiet);
    }
    let alive = match check.alive {
        Some(true) => format!("{} processes", check.processes),
        Some(false) => "processes gone".to_string(),
        None => "processes unknown".to_string(),
    };
    let cpu = span(i64::try_from(check.cpu_secs).unwrap_or(i64::MAX));
    let said = format!(
        "{alive} · CPU {cpu} · {} crates compiled · {} tests finished",
        check.compiled, check.tests_finished
    );
    info.fact("Check", &said, Value::Quiet);
    for test in check.tests_running.iter().take(TESTS_SHOWN) {
        let ran = span(i64::try_from(test.secs).unwrap_or(i64::MAX));
        info.fact("Testing", &format!("{} · {ran}", test.name), Value::Quiet);
    }
}

/// A step's row: its dot, its name, and what it does or took.
fn stage_row(info: &mut Info<'_>, stage: &StageView, width: usize, theme: &Theme, now: i64) {
    let dot = match (stage.started, stage.ended, stage.passed) {
        (_, Some(_), Some(false)) => StatusDot::Failed,
        (_, Some(_), _) => StatusDot::Ok,
        (Some(_), None, _) => StatusDot::Busy,
        (None, ..) => StatusDot::Off,
    };
    let took = stage
        .started
        .map(|started| span(stage.ended.unwrap_or(now) - started));
    let detail = match (stage.said.as_deref(), took) {
        (Some(said), Some(took)) => format!("{took} · {said}"),
        (Some(said), None) => said.to_string(),
        (None, Some(took)) => took,
        (None, None) => String::new(),
    };
    info.marked(
        (dot.glyph(), dot.color(theme)),
        (&stage.stage, width),
        &detail,
    );
}

/// The feed's lines said in `stage`.
fn lines_of<'a>(
    live: &'a MergeLiveView,
    stage: &'a StageView,
) -> impl Iterator<Item = &'a FeedLineView> {
    live.lines
        .iter()
        .filter(move |line| line.stage.as_deref() == Some(stage.stage.as_str()))
}

/// What happens right now: the test count and the status.
fn right_now(live: &MergeLiveView) -> Option<String> {
    let tests = live
        .tests
        .filter(|(_, total)| *total > 0)
        .map(|(done, total)| format!("{done}/{total} tests"));
    match (tests, live.status.as_deref()) {
        (Some(tests), Some(status)) => Some(format!("{tests} · {status}")),
        (Some(tests), None) => Some(tests),
        (None, Some(status)) => Some(status.to_string()),
        (None, None) => None,
    }
}

/// A feed line `room` columns wide after its indent: shown as the run's
/// output is (`run_output`), runner paths shortened before it is cut to
/// fit, and a failure whole in `error`.
fn feed_line(line: &FeedLineView, room: usize, look: OutputLook) -> Line<'static> {
    let text = truncate_line(&shown_text(&line.text), room);
    let mut spans = vec![Span::raw(FEED_INDENT)];
    match line.tone {
        FeedTone::Bad => spans.push(Span::styled(text, look.failure)),
        FeedTone::Plain | FeedTone::Good => spans.extend(styled(&text, look)),
    }
    Line::from(spans)
}
