//! The channels' system members ([`SystemMember`]), as MEMBERS lists them
//! after the agents: each channel's merge runner, as its merge queue last
//! published it, and the desktop's supervisor, as it started this run.
//!
//! # Invariants
//!
//! - Neither is stored, joins a channel or has a chat: their rows are
//!   made anew for every channel list, from the queue's last view and
//!   the environment the supervisor started the app with.
//! - A channel whose project has no merge queue open lists no merge
//!   runner; every channel lists the supervisor, off when there is none.

use crate::app_log::watchdog::{LAST_END, RESTARTED_AT, RESTARTS, SUPERVISED};
use aura_ui::events::{
    pr_number, AgentSummary, MergeEntryView, MergeQueueView, MergeStateView, SystemMember,
};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

/// Each channel's merge runner row, as its queue last published it.
static RUNNERS: Mutex<Option<HashMap<String, AgentSummary>>> = Mutex::new(None);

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

/// The system member rows of channel `channel_id`, in MEMBERS' order.
pub(super) fn rows(channel_id: &str) -> Vec<AgentSummary> {
    let runner = RUNNERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|rows| rows.get(channel_id).cloned());
    runner
        .into_iter()
        .chain([supervisor_row(channel_id, supervisor())])
        .collect()
}

/// Channel `channel_id`'s merge runner now shows `row`; whether its row
/// changed.
pub(crate) fn set_runner(channel_id: &str, row: AgentSummary) -> bool {
    let mut rows = RUNNERS.lock().unwrap_or_else(PoisonError::into_inner);
    let rows = rows.get_or_insert_with(HashMap::new);
    rows.insert(channel_id.to_string(), row.clone()) != Some(row)
}

/// Channel `channel_id`'s merge runner row, for its queue's `view` and,
/// when a cloud runner lands its merges, what that `says`.
pub(crate) fn runner_row(
    channel_id: &str,
    view: &MergeQueueView,
    says: Option<&RunnerSays>,
) -> AgentSummary {
    runner_row_at(channel_id, view, says, chrono::Utc::now().timestamp())
}

/// [`runner_row`] at `now`, Unix seconds. While merges run it names them
/// (`q830 · RUS271 #424 · test · since 18:51`, or `batch of 3 · build ·
/// since 18:51`); else it says where merges land and what waits. A run
/// silent past [`aura_ui::events::STUCK_AFTER`] shows in red.
fn runner_row_at(
    channel_id: &str,
    view: &MergeQueueView,
    says: Option<&RunnerSays>,
    now: i64,
) -> AgentSummary {
    let count = |state| view.entries.iter().filter(|e| e.state == state).count();
    let (queued, landing) = (
        count(MergeStateView::Queued),
        count(MergeStateView::Running),
    );
    let running = view.running();
    let title = if running.is_empty() {
        let place = says.map_or("On this computer", |says| says.title.as_str());
        let place = match &view.paused {
            Some(held) => format!("Held: {held}"),
            None => place.to_string(),
        };
        let counts = match queued {
            0 => String::new(),
            queued => format!(" · {queued} queued"),
        };
        format!("{place}{counts}")
    } else {
        let queued = match queued {
            0 => String::new(),
            queued => format!(" · {queued} queued"),
        };
        format!("{}{queued}", running_title(view, &running))
    };
    let error = view
        .broken
        .as_ref()
        .map(|why| format!("{} is broken: {why}", view.target))
        .or_else(|| says.and_then(|says| says.error.clone()))
        .or_else(|| stuck_line(view, &running, now));
    system_row(
        SystemMember::MergeRunner,
        channel_id,
        title,
        error,
        landing > 0 || says.is_some_and(|says| says.busy),
    )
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

fn system_row(
    member: SystemMember,
    channel_id: &str,
    title: String,
    error: Option<String>,
    running: bool,
) -> AgentSummary {
    AgentSummary {
        id: member.row_id(channel_id),
        name: member.name().to_string(),
        definition: Some(member.name().to_string()),
        code: Some(member.code().to_string()),
        title: Some(title),
        error,
        running,
        system: Some(member),
        ..AgentSummary::default()
    }
}

/// What the supervisor told this run of the app as it started it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Supervisor {
    /// Whether a supervisor started it
    on: bool,
    /// How many times it started the app again
    restarts: u32,
    /// How the run before this one ended, and when this one began, in
    /// Unix milliseconds
    last: Option<(String, u64)>,
}

fn supervisor() -> &'static Supervisor {
    static SEEN: OnceLock<Supervisor> = OnceLock::new();
    SEEN.get_or_init(|| {
        let var = |name| std::env::var(name).ok();
        Supervisor {
            on: var(SUPERVISED).is_some(),
            restarts: var(RESTARTS).and_then(|n| n.parse().ok()).unwrap_or(0),
            last: var(LAST_END).zip(var(RESTARTED_AT).and_then(|at| at.parse().ok())),
        }
    })
}

fn supervisor_row(channel_id: &str, seen: &Supervisor) -> AgentSummary {
    let title = match (seen.on, &seen.last) {
        (false, _) => "Off: this run isn't started again after a crash".to_string(),
        (true, None) => "Watching the app".to_string(),
        (true, Some((how, at_ms))) => {
            let at = i64::try_from(*at_ms)
                .ok()
                .and_then(chrono::DateTime::from_timestamp_millis)
                .map(|at| at.with_timezone(&chrono::Local).format("%H:%M").to_string())
                .unwrap_or_default();
            let times = match seen.restarts {
                1 => "once".to_string(),
                n => format!("{n} times"),
            };
            format!("Watching; started the app again {times}, last at {at} after it {how}")
        }
    };
    system_row(SystemMember::Supervisor, channel_id, title, None, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_ui::events::MergeEntryView;

    fn entry(state: MergeStateView) -> MergeEntryView {
        MergeEntryView {
            state,
            ..MergeEntryView::default()
        }
    }

    fn view(states: &[MergeStateView]) -> MergeQueueView {
        MergeQueueView {
            target: "main".to_string(),
            entries: states.iter().copied().map(entry).collect(),
            ..MergeQueueView::default()
        }
    }

    #[test]
    fn a_queue_on_this_computer_says_so_with_what_waits() {
        use MergeStateView::{Merged, Queued};
        let row = runner_row("c1", &view(&[Queued, Queued, Merged]), None);
        assert_eq!(row.id, "system:merge-runner:c1");
        assert_eq!(row.definition.as_deref(), Some("merge-runner"));
        assert_eq!(row.title.as_deref(), Some("On this computer · 2 queued"));
        assert!(!row.running);
        assert_eq!(row.error, None);
        assert_eq!(row.system, Some(SystemMember::MergeRunner));
        let idle = runner_row("c1", &view(&[Merged]), None);
        assert_eq!(idle.title.as_deref(), Some("On this computer"));
        assert!(!idle.running);
    }

    /// A queue with `q830` of RUS271's PR #424 under test since `started`
    /// (Unix seconds), in its test step, last heard at `heard`, and one
    /// merge waiting.
    fn testing(started: i64, heard: i64) -> MergeQueueView {
        let at = chrono::DateTime::from_timestamp(started, 0).unwrap_or_default();
        let mut queue = view(&[MergeStateView::Queued]);
        queue.entries.push(MergeEntryView {
            id: "q830".to_string(),
            agent: Some("RUS271".to_string()),
            pr: Some("https://github.com/o/r/pull/424".to_string()),
            started_at: Some(at.to_rfc3339()),
            ..entry(MergeStateView::Running)
        });
        queue.live.push(aura_ui::events::MergeLiveView {
            id: "q830".to_string(),
            running: true,
            started: Some(started),
            heard: Some(heard),
            stages: vec![aura_ui::events::StageView {
                stage: "test".to_string(),
                started: Some(started),
                ..aura_ui::events::StageView::default()
            }],
            ..aura_ui::events::MergeLiveView::default()
        });
        queue
    }

    #[test]
    fn a_merge_under_test_is_named_with_its_owner_pr_step_and_start() {
        let started = 1_700_000_000;
        let since = chrono::DateTime::from_timestamp(started, 0)
            .unwrap_or_default()
            .with_timezone(&chrono::Local)
            .format("%H:%M")
            .to_string();
        let row = runner_row_at("c1", &testing(started, started), None, started + 60);
        assert_eq!(
            row.title.as_deref(),
            Some(format!("q830 · RUS271 #424 · test · since {since} · 1 queued").as_str())
        );
        assert!(row.running);
        assert_eq!(row.error, None);

        let mut batch = testing(started, started);
        batch.entries.push(MergeEntryView {
            id: "q831".to_string(),
            started_at: batch.entries[1].started_at.clone(),
            ..entry(MergeStateView::Running)
        });
        let row = runner_row_at("c1", &batch, None, started + 60);
        assert_eq!(
            row.title.as_deref(),
            Some(format!("batch of 2 · test · since {since} · 1 queued").as_str())
        );
    }

    #[test]
    fn a_merge_silent_past_the_stuck_time_shows_in_red() {
        let started = 1_700_000_000;
        let quiet = runner_row_at(
            "c1",
            &testing(started, started),
            None,
            started + aura_ui::events::QUIET_AFTER,
        );
        assert_eq!(quiet.error, None, "quiet is not stuck yet");
        let stuck = runner_row_at("c1", &testing(started, started), None, started + 12 * 60);
        assert_eq!(
            stuck.error.as_deref(),
            Some("q830: no word from the run for 12 min")
        );
    }

    #[test]
    fn a_runner_that_cant_be_reached_or_a_broken_target_shows_in_red() {
        let says = RunnerSays {
            title: "Waiting on aura-queue-1".to_string(),
            error: Some("aura-queue-1 can't be reached; merges wait".to_string()),
            busy: false,
        };
        let row = runner_row("c1", &view(&[MergeStateView::Queued]), Some(&says));
        assert_eq!(
            row.title.as_deref(),
            Some("Waiting on aura-queue-1 · 1 queued")
        );
        assert_eq!(row.error, says.error);
        let mut broken = view(&[]);
        broken.broken = Some("tests fail".to_string());
        let row = runner_row("c1", &broken, Some(&says));
        assert_eq!(row.error.as_deref(), Some("main is broken: tests fail"));
    }

    #[test]
    fn a_held_queue_says_who_held_it() {
        let mut held = view(&[MergeStateView::Queued]);
        held.paused = Some("by you".to_string());
        let row = runner_row("c1", &held, None);
        assert_eq!(row.title.as_deref(), Some("Held: by you · 1 queued"));
    }

    #[test]
    fn the_supervisor_says_whether_it_watches_and_how_often_it_restarted() {
        let off = supervisor_row("c1", &Supervisor::default());
        assert!(off.title.unwrap().starts_with("Off"));
        let on = Supervisor {
            on: true,
            ..Supervisor::default()
        };
        assert_eq!(
            supervisor_row("c1", &on).title.as_deref(),
            Some("Watching the app")
        );
        let restarted = Supervisor {
            on: true,
            restarts: 2,
            last: Some(("froze".to_string(), 0)),
        };
        let title = supervisor_row("c1", &restarted).title.unwrap();
        assert!(
            title.contains("2 times") && title.ends_with("after it froze"),
            "{title}"
        );
    }

    #[test]
    fn a_runner_row_changes_only_when_what_it_shows_does() {
        let row = runner_row("set-c9", &view(&[]), None);
        assert!(set_runner("set-c9", row.clone()));
        assert!(!set_runner("set-c9", row));
        assert_eq!(rows("set-c9").len(), 2);
        assert_eq!(rows("set-none").len(), 1, "the supervisor alone");
    }
}
