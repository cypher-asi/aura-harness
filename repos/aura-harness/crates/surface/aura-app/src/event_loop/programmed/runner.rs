//! A repo's merge runner as a programmed agent's instance: what it does
//! now, what is wrong, how it stands and where it runs, from the hub's
//! copy of the queue and, with a cloud runner, what its hook last saw.
//!
//! Everything here is pure: the table ([`super`]) feeds it the queue's
//! view and the hook's [`RunnerFacts`], and keeps what it returns.

use aura_engine_cloud::queue_runner::status::RunnerState;
use aura_ui::events::{
    pr_number, InstancePlace, InstanceState, MergeEntryView, MergeLiveView, MergeQueueView,
    MergeStateView, RunState,
};

/// What a repo's cloud runner says of itself, for its member row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RunnerSays {
    /// Where merges land now (`Landing on aura-queue-8ca3`)
    pub(crate) title: String,
    /// Why merges wait for it, when they do
    pub(crate) error: Option<String>,
    /// Whether it is starting or landing
    pub(crate) busy: bool,
}

/// What a repo's cloud runner hook last saw of its runner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RunnerFacts {
    /// Its state, as its last poll found it
    pub(crate) state: RunnerState,
    /// Its machine, once started
    pub(crate) machine: Option<String>,
    /// When its machine came up, Unix milliseconds
    pub(crate) started_ms: Option<u64>,
    /// Whether the app's supervision found it in trouble
    pub(crate) trouble: bool,
    /// Whether it may be stopped now
    pub(crate) stoppable: bool,
    /// What its member row says of it
    pub(crate) says: RunnerSays,
}

/// What a merge runner's row and instance say: what it does, what is
/// wrong, and whether it is busy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RunnerStatus {
    pub(crate) title: String,
    pub(crate) error: Option<String>,
    pub(crate) busy: bool,
}

/// The runner's status for its queue's `view` and, when a cloud runner
/// lands its merges, what that `says`, at `now` (Unix seconds). While
/// merges run it names them (`q830 · RUS271 #424 · test 4 of ~12 min ·
/// since 18:51`, or `batch of 3 · build 2 of ~9 min · since 18:51`);
/// else it says where merges land
/// and what waits. A run silent past [`aura_ui::events::STUCK_AFTER`] is
/// its error.
pub(crate) fn runner_status(
    view: &MergeQueueView,
    says: Option<&RunnerSays>,
    now: i64,
) -> RunnerStatus {
    let landing = view
        .entries
        .iter()
        .filter(|e| e.state == MergeStateView::Running)
        .count();
    let running = view.running();
    let place = says.map_or(LOCAL_PLACE, |says| says.title.as_str());
    let title = title_with(view, &running, place, now);
    let error = view
        .broken
        .as_ref()
        .map(|why| format!("{} is broken: {why}", view.target))
        .or_else(|| says.and_then(|says| says.error.clone()))
        .or_else(|| stuck_line(view, &running, now));
    RunnerStatus {
        title,
        error,
        busy: landing > 0 || says.is_some_and(|says| says.busy),
    }
}

/// Where merges land while no cloud runner does.
const LOCAL_PLACE: &str = "On this computer";

/// What the runner's instance in AGENTS says it does now, for its
/// queue's `view` and its hook's `facts`: [`runner_status`]'s title, but
/// without the routine words of a cloud runner that is only up or
/// starting (`Ready on aura-queue-1`, `Starting its cloud runner`).
/// Merges under test, a hold, what waits, landing, sleep, this computer
/// and trouble are still said, at `now` (Unix seconds); empty when
/// nothing is.
pub(crate) fn instance_title(
    view: &MergeQueueView,
    facts: Option<&RunnerFacts>,
    now: i64,
) -> String {
    let routine = facts.is_some_and(|facts| {
        !facts.trouble && matches!(facts.state, RunnerState::Idle | RunnerState::Starting)
    });
    let place = match facts {
        _ if routine => "",
        Some(facts) => facts.says.title.as_str(),
        None => LOCAL_PLACE,
    };
    title_with(view, &view.running(), place, now)
}

/// The title of a queue's runner at `now`: the merges under test, else a
/// hold or `place`, then how many wait, the parts joined with ` · ` and
/// empty ones left out.
fn title_with(view: &MergeQueueView, running: &[&MergeEntryView], place: &str, now: i64) -> String {
    let queued = view
        .entries
        .iter()
        .filter(|e| e.state == MergeStateView::Queued)
        .count();
    let queued = match queued {
        0 => String::new(),
        queued => format!("{queued} queued"),
    };
    let what = if running.is_empty() {
        match &view.paused {
            Some(held) => format!("Held: {held}"),
            None => place.to_string(),
        }
    } else {
        running_title(view, running, now)
    };
    [what, queued]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// How the runner stands and where it runs, from its hook's `facts`
/// (`None`: the queue has no cloud runner and lands on this computer)
/// and its queue's `view`, at `now`:
///
/// | | when |
/// |---|---|
/// | stopped | the user stopped the cloud runner |
/// | stuck | it can't be reached or started, it is in trouble, or a run went silent |
/// | running | merges are under test, or it is starting or landing |
/// | idle | anything else |
///
/// It runs on its cloud machine while it has one and isn't stopped or
/// handing the queue back from this computer.
pub(crate) fn runner_state(
    facts: Option<&RunnerFacts>,
    view: &MergeQueueView,
    now: i64,
) -> (InstanceState, InstancePlace) {
    let cloud_state = facts.map(|facts| facts.state);
    let running = view.running();
    let state = if cloud_state == Some(RunnerState::Stopped) {
        InstanceState::Stopped
    } else if matches!(
        cloud_state,
        Some(RunnerState::Unreachable | RunnerState::StartFailed)
    ) || facts.is_some_and(|facts| facts.trouble)
        || stuck_line(view, &running, now).is_some()
    {
        InstanceState::Stuck
    } else if !running.is_empty()
        || matches!(
            cloud_state,
            Some(RunnerState::Starting | RunnerState::Landing)
        )
    {
        InstanceState::Running
    } else {
        InstanceState::Idle
    };
    let place = match facts {
        Some(RunnerFacts {
            machine: Some(machine),
            state,
            ..
        }) if !matches!(state, RunnerState::Stopped | RunnerState::HandingBack) => {
            InstancePlace::Cloud {
                machine: machine.clone(),
            }
        }
        _ => InstancePlace::Local,
    };
    (state, place)
}

/// What the merges under test do: the one's id, owner, PR, step and
/// start, or a batch's size, step and start. The step says how long it
/// has run of its usual time (`test 11 of ~12 min`, `test 14 min, usual
/// 12`) and the tests finished of all once it counts them, so a long
/// step reads as under way.
fn running_title(view: &MergeQueueView, running: &[&MergeEntryView], now: i64) -> String {
    let Some(first) = running.first() else {
        return String::new();
    };
    let step = step_said(view.live_of(&first.id), now);
    let since = first
        .started_at
        .as_deref()
        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
        .map(|at| at.with_timezone(&chrono::Local).format("%H:%M").to_string());
    let since = since.map(|at| format!(" · since {at}")).unwrap_or_default();
    if running.len() > 1 {
        return format!("batch of {} · {step}{since}", running.len());
    }
    let owner = first
        .agent
        .as_deref()
        .filter(|agent| !agent.is_empty())
        .map(|agent| format!(" · {agent}"))
        .unwrap_or_default();
    let pr = first
        .pr
        .as_deref()
        .and_then(pr_number)
        .map(|number| format!(" #{number}"))
        .unwrap_or_default();
    let owned = match (owner.is_empty(), pr.is_empty()) {
        (true, false) => format!(" ·{pr}"),
        _ => format!("{owner}{pr}"),
    };
    format!("{}{owned} · {step}{since}", first.id)
}

/// The step `live` runs at `now`: its name, how long it has run, and
/// how long it usually takes, in seconds.
fn open_step(live: &MergeLiveView, now: i64) -> Option<(&str, i64, Option<i64>)> {
    let stage = live.open_stage()?;
    let ran = (now - stage.started?).max(0);
    Some((stage.stage.as_str(), ran, stage.usual))
}

/// `test 11 of ~12 min · 340/900 tests`, `test 14 min, usual 12`,
/// `build 3 min`, or `starting` before a step is marked.
fn step_said(live: Option<&MergeLiveView>, now: i64) -> String {
    let Some(live) = live else {
        return "starting".to_string();
    };
    let Some((stage, ran, usual)) = open_step(live, now) else {
        return "starting".to_string();
    };
    let ran_min = ran / 60;
    let time = match usual.map(|usual| (usual + 59) / 60) {
        Some(usual) if ran_min <= usual => format!("{stage} {ran_min} of ~{usual} min"),
        Some(usual) => format!("{stage} {ran_min} min, usual {usual}"),
        None => format!("{stage} {ran_min} min"),
    };
    match live.tests {
        Some((done, total)) if stage == "test" && total > 0 => {
            format!("{time} · {done}/{total} tests")
        }
        _ => time,
    }
}

/// `q830: no word from the run for 12 min` (or what its heartbeat says:
/// `q830: idle 6 min, likely hung`), for the first merge under test that
/// is stuck at `now`. Silence with no heartbeat to say why only tells
/// that nothing was heard, not that the run hangs: a step still within
/// half again its usual time is left to run, and one past it is said
/// to be.
fn stuck_line(view: &MergeQueueView, running: &[&MergeEntryView], now: i64) -> Option<String> {
    running.iter().find_map(|entry| {
        let live = view.live_of(&entry.id)?;
        let quiet = live.quiet_at(now)?;
        if !quiet.stuck {
            return None;
        }
        if !matches!(quiet.state, RunState::Talking | RunState::Quiet) {
            return Some(format!("{}: {}", entry.id, quiet.label()));
        }
        let silent = format!(
            "{}: no word from the run for {} min",
            entry.id,
            quiet.secs / 60
        );
        match open_step(live, now) {
            Some((_, ran, Some(usual))) if ran * 2 <= usual * 3 => None,
            Some((stage, _, Some(usual))) => Some(format!(
                "{silent}; {stage} is past its usual {} min",
                (usual + 59) / 60
            )),
            _ => Some(silent),
        }
    })
}
