//! What a BENCH item says beyond its name: the status dot of a benchmark,
//! and the muted second row of every item, as pure functions of what the
//! session sent and of `now`, so tests need no clock.
//!
//! ```text
//! gate vs opus-5-5 · A 3–1 B · 2 h ago       a benchmark
//! 1/2 runs · checks 1/2                      an arm
//! ✓ check · $0.41 · 3 h ago                  a run that ended
//! running · opus-5-5                         a run under way
//! Write the escape tests · 3 h ago           an agent a run spawned
//! ```

use super::label::arms;
use crate::components::{relative_time, StatusDot};
use crate::events::{AgentSummary, BenchStatus, BenchView};
use crate::renderer::benchmarks::short_model;
use chrono::{DateTime, Local, TimeZone};

/// How a benchmark stands, as its dot: queued until a run starts, busy
/// while runs go, done when every run ended clean, failed when one
/// errored or failed its check, off once stopped or put away.
pub(super) fn bench_dot(view: &BenchView) -> StatusDot {
    match view.status {
        BenchStatus::Running if view.runs.is_empty() && view.live.is_empty() => StatusDot::Waiting,
        BenchStatus::Running => StatusDot::Busy,
        BenchStatus::Done | BenchStatus::Applied(_) => {
            let failed = view
                .runs
                .iter()
                .any(|run| run.error.is_some() || run.check_passed == Some(false));
            if failed {
                StatusDot::Failed
            } else {
                StatusDot::Ok
            }
        }
        BenchStatus::Cancelled | BenchStatus::Dismissed => StatusDot::Off,
    }
}

/// A benchmark's second row: what it compares, its result and when it
/// started, the parts it has, joined with ` · `.
pub(super) fn bench_detail(view: &BenchView, now: &DateTime<Local>) -> String {
    let parts = [arms(view), result(view), when(view.started_ms, now)];
    join(parts)
}

/// `A 3–1 B` from the judge, else `checks 7/10`, else `4/10 runs`.
fn result(view: &BenchView) -> Option<String> {
    let [a, b] = &view.arms;
    if a.judge_wins + a.judge_losses + a.judge_ties > 0 {
        return Some(format!("A {}–{} B", a.judge_wins, b.judge_wins));
    }
    let (passed, run) = (
        a.checks_passed + b.checks_passed,
        a.checks_run + b.checks_run,
    );
    if run > 0 {
        return Some(format!("checks {passed}/{run}"));
    }
    let (finished, runs) = (a.finished + b.finished, a.runs + b.runs);
    (runs > 0).then(|| format!("{finished}/{runs} runs"))
}

/// The second row of an agent of an unfolded benchmark: an arm's runs
/// and checks, a run's outcome, cost and time (or that it runs, and on
/// what), or a spawned agent's title and time.
pub(super) fn agent_detail(
    view: &BenchView,
    agent: &AgentSummary,
    arm: bool,
    now: &DateTime<Local>,
) -> String {
    if arm {
        return arm_detail(view, agent);
    }
    let ago = agent.last_active_ms.and_then(|ms| when(ms, now));
    if let Some(run) = view.runs.iter().find(|run| run.agent_id == agent.id) {
        let outcome = if run.error.is_some() {
            Some("error".to_string())
        } else {
            run.check_passed
                .map(|passed| if passed { "✓ check" } else { "✗ check" }.to_string())
        };
        let cost = (run.cost_usd > 0.0).then(|| format!("${:.2}", run.cost_usd));
        return join([outcome, cost, ago]);
    }
    if let Some(live) = view.live.iter().find(|live| live.name == run_name(agent)) {
        let model = live
            .model
            .as_deref()
            .map(|model| short_model(model).to_string());
        return join([Some("running".to_string()), model, None]);
    }
    let title = agent
        .title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map(str::to_string);
    join([title, ago, None])
}

/// An arm's second row: how many of its runs ended, and its checks.
fn arm_detail(view: &BenchView, agent: &AgentSummary) -> String {
    let Some(arm) = arm_of(agent).and_then(|at| view.arms.get(at)) else {
        return String::new();
    };
    let runs = (arm.runs > 0).then(|| format!("{}/{} runs", arm.finished, arm.runs));
    let checks =
        (arm.checks_run > 0).then(|| format!("checks {}/{}", arm.checks_passed, arm.checks_run));
    join([runs, checks, None])
}

/// The arm an arm's agent leads, from its name, `A · gate`: 0 for A, 1
/// for B.
fn arm_of(agent: &AgentSummary) -> Option<usize> {
    match agent.name.trim().chars().next()? {
        'A' => Some(0),
        'B' => Some(1),
        _ => None,
    }
}

/// What a run's agent goes by in the run list: its name's first word,
/// `a-1` of `a-1 · fix the parser`.
pub(super) fn run_name(agent: &AgentSummary) -> &str {
    agent.name.split_whitespace().next().unwrap_or_default()
}

/// The short id at an agent row's right end: the arm's letter, or a
/// run's name; nothing for a spawned agent.
pub(super) fn agent_code<'a>(
    view: &BenchView,
    agent: &'a AgentSummary,
    arm: bool,
) -> Option<&'a str> {
    if arm {
        return arm_of(agent).map(|at| if at == 0 { "A" } else { "B" });
    }
    let name = run_name(agent);
    let is_run = view.runs.iter().any(|run| run.agent_id == agent.id)
        || view.live.iter().any(|live| live.name == name);
    is_run.then_some(name)
}

/// `then_ms` as [`relative_time`] says it at `now`; `None` for no time.
fn when(then_ms: u64, now: &DateTime<Local>) -> Option<String> {
    let ms = i64::try_from(then_ms).ok().filter(|&ms| ms > 0)?;
    let then = Local.timestamp_millis_opt(ms).single()?;
    Some(relative_time(&then, now))
}

/// The parts there are, joined with ` · `.
fn join<const N: usize>(parts: [Option<String>; N]) -> String {
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

#[cfg(test)]
mod tests;
