//! A repo's merge runner as a programmed agent's instance: what it does
//! now, what is wrong, how it stands and where it runs, from the hub's
//! copy of the queue and, with a cloud runner, what its hook last saw.
//!
//! Everything here is pure: the table ([`super`]) feeds it the queue's
//! view and the hook's [`RunnerFacts`], and keeps what it returns.

use aura_engine_cloud::queue_runner::status::RunnerState;
use aura_ui::events::{
    pr_number, InstancePlace, InstanceState, MergeEntryView, MergeQueueView, MergeStateView,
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
/// merges run it names them (`q830 · RUS271 #424 · test · since 18:51`,
/// or `batch of 3 · build · since 18:51`); else it says where merges land
/// and what waits. A run silent past [`aura_ui::events::STUCK_AFTER`] is
/// its error.
pub(crate) fn runner_status(
    view: &MergeQueueView,
    says: Option<&RunnerSays>,
    now: i64,
) -> RunnerStatus {
    let count = |state| view.entries.iter().filter(|e| e.state == state).count();
    let (queued, landing) = (
        count(MergeStateView::Queued),
        count(MergeStateView::Running),
    );
    let running = view.running();
    let queued = match queued {
        0 => String::new(),
        queued => format!(" · {queued} queued"),
    };
    let title = if running.is_empty() {
        let place = says.map_or("On this computer", |says| says.title.as_str());
        let place = match &view.paused {
            Some(held) => format!("Held: {held}"),
            None => place.to_string(),
        };
        format!("{place}{queued}")
    } else {
        format!("{}{queued}", running_title(view, &running))
    };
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

/// How the runner stands and where it runs, from its hook's `facts`
/// (`None`: the queue has no cloud runner and lands on this computer)
/// and its queue's `view`, at `now`:
///
/// | | when |
/// |---|---|
/// | stopped | the cloud runner was stopped, by the user or a hand-back |
/// | stuck | it can't be reached or started, it is in trouble, or a run went silent |
/// | running | merges are under test, or it is starting or landing |
/// | idle | anything else |
///
/// It runs on its cloud machine while it has one and isn't stopped or
/// fallen back to this computer.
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
        }) if !matches!(state, RunnerState::Stopped | RunnerState::Fallback) => {
            InstancePlace::Cloud {
                machine: machine.clone(),
            }
        }
        _ => InstancePlace::Local,
    };
    (state, place)
}

/// What the merges under test do: the one's id, owner, PR, step and
/// start, or a batch's size, step and start.
fn running_title(view: &MergeQueueView, running: &[&MergeEntryView]) -> String {
    let Some(first) = running.first() else {
        return String::new();
    };
    let step = view
        .live_of(&first.id)
        .and_then(|live| live.open_stage())
        .map_or("starting", |stage| stage.stage.as_str());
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

/// `q830: no word from the run for 12 min`, for the first merge under
/// test that is stuck at `now`.
fn stuck_line(view: &MergeQueueView, running: &[&MergeEntryView], now: i64) -> Option<String> {
    running.iter().find_map(|entry| {
        let quiet = view.live_of(&entry.id)?.quiet_at(now)?;
        quiet.stuck.then(|| {
            format!(
                "{}: no word from the run for {} min",
                entry.id,
                quiet.secs / 60
            )
        })
    })
}
