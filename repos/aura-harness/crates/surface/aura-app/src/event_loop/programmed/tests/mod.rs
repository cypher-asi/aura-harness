//! The programmed agents' instances: the merge runner's status, state
//! and code, and the supervisor's.

use super::*;
use aura_engine_cloud::queue_runner::status::RunnerState;
use aura_ui::events::{MergeEntryView, MergeStateView};

mod runner;
mod supervisor;

pub(super) fn entry(state: MergeStateView) -> MergeEntryView {
    MergeEntryView {
        state,
        ..MergeEntryView::default()
    }
}

pub(super) fn view(states: &[MergeStateView]) -> MergeQueueView {
    MergeQueueView {
        target: "main".to_string(),
        entries: states.iter().copied().map(entry).collect(),
        ..MergeQueueView::default()
    }
}

/// What a cloud runner's hook saw: `state` on `aura-queue-1`.
pub(super) fn facts(state: RunnerState) -> RunnerFacts {
    RunnerFacts {
        state,
        machine: Some("aura-queue-1".to_string()),
        started_ms: Some(1_000),
        trouble: false,
        stoppable: state != RunnerState::Stopped,
        says: RunnerSays {
            title: "Ready on aura-queue-1".to_string(),
            error: None,
            busy: false,
        },
    }
}

fn update(key: &str, facts: Option<RunnerFacts>) -> RunnerUpdate {
    RunnerUpdate {
        key: key.to_string(),
        label: "aura-harness".to_string(),
        facts,
    }
}

/// A supervisor that started this run.
fn watching() -> Supervisor {
    Supervisor {
        on: true,
        started_ms: Some(5_000),
        ..Supervisor::default()
    }
}

#[test]
fn runners_are_numbered_as_their_queues_are_first_published() {
    let one = update("/numbered/one", None);
    let two = update("/numbered/two", None);
    let views = [("num-c1".to_string(), view(&[]))];
    set_runner(&one, &views, 1_000);
    set_runner(&two, &[("num-c2".to_string(), view(&[]))], 1_000);
    set_runner(&one, &views, 2_000);
    let first = code_of("/numbered/one").unwrap();
    let second = code_of("/numbered/two").unwrap();
    let number = |code: &str| code.trim_start_matches("MRU").parse::<usize>().unwrap();
    assert!(first.starts_with("MRU") && second.starts_with("MRU"));
    assert_eq!(number(&second), number(&first) + 1);
    let instance = all()
        .into_iter()
        .find(|instance| instance.code == first)
        .unwrap();
    assert_eq!(instance.agent, ProgrammedAgent::MergeRunner);
    assert_eq!(instance.label, "aura-harness");
    assert_eq!(instance.started_ms, Some(1_000), "first published");
    assert_eq!(instance.channels, ["num-c1"]);
    assert_eq!(code_of("/never/published"), None);
}

#[test]
fn a_runner_row_changes_only_when_what_it_shows_does() {
    let key = update("/rows/c9", None);
    let views = [("set-c9".to_string(), view(&[]))];
    let first = set_runner(&key, &views, 1_000);
    assert!(first.members && first.instance);
    let again = set_runner(&key, &views, 2_000);
    assert!(!again.members && !again.instance);
    let rows = member_rows_with("set-c9", &Supervisor::default());
    assert_eq!(rows.len(), 1, "no supervisor started this run");
    assert_eq!(rows[0].id, "system:merge-runner:set-c9");
    assert_eq!(rows[0].code, code_of("/rows/c9"));
    assert_eq!(rows[0].system, Some(ProgrammedAgent::MergeRunner));
    assert_eq!(member_rows_with("set-c9", &watching()).len(), 2);
    assert_eq!(member_rows_with("set-none", &watching()).len(), 1);
    assert!(member_rows_with("set-none", &Supervisor::default()).is_empty());
}

#[test]
fn a_change_of_state_goes_into_the_runners_recent() {
    let views = [("recent-c1".to_string(), view(&[]))];
    set_runner(
        &update("/recent", Some(facts(RunnerState::Idle))),
        &views,
        1_000,
    );
    set_runner(
        &update("/recent", Some(facts(RunnerState::Unreachable))),
        &views,
        2_000,
    );
    let code = code_of("/recent").unwrap();
    let instance = all().into_iter().find(|i| i.code == code).unwrap();
    assert_eq!(instance.state, InstanceState::Stuck);
    assert_eq!(instance.recent.len(), 1);
    assert_eq!(instance.recent[0].at_ms, 2_000);
    assert!(instance.recent[0].text.starts_with("stuck"));
    assert!(instance.stoppable);
    assert_eq!(instance.started_ms, Some(1_000), "its machine's start");
}

#[test]
fn a_ready_runner_says_so_in_members_but_not_in_agents() {
    let views = [("ready-c1".to_string(), view(&[]))];
    set_runner(
        &update("/ready", Some(facts(RunnerState::Idle))),
        &views,
        1_000,
    );
    let code = code_of("/ready").unwrap();
    let instance = all().into_iter().find(|i| i.code == code).unwrap();
    assert_eq!(instance.title, "", "AGENTS shows its dot and cloud alone");
    assert_eq!(instance.error, None);
    let rows = member_rows_with("ready-c1", &Supervisor::default());
    assert_eq!(rows[0].title.as_deref(), Some("Ready on aura-queue-1"));
    set_runner(
        &update("/ready", Some(facts(RunnerState::Unreachable))),
        &views,
        2_000,
    );
    let instance = all().into_iter().find(|i| i.code == code).unwrap();
    assert_eq!(
        instance.title, "Ready on aura-queue-1",
        "a stuck runner is said"
    );
}

#[test]
fn the_supervisor_is_an_instance_only_when_one_started_this_run() {
    assert_eq!(
        supervisor_instance(&Supervisor::default(), "SUP1", &[], Liveness::Watching),
        None
    );
    let recent = [InstanceEvent {
        at_ms: 7,
        text: "Started the app again after it froze".to_string(),
    }];
    let instance = supervisor_instance(&watching(), "SUP1", &recent, Liveness::Watching).unwrap();
    assert_eq!(instance.agent, ProgrammedAgent::Supervisor);
    assert_eq!(instance.code, "SUP1");
    assert_eq!(instance.state, InstanceState::Running);
    assert_eq!(instance.place, InstancePlace::Local);
    assert_eq!(instance.started_ms, Some(5_000));
    assert_eq!(
        instance.title, "",
        "AGENTS shows its dot alone while it watches"
    );
    let rows = member_rows_with("sup-c1", &watching());
    let row = rows.last().unwrap();
    assert_eq!(row.system, Some(ProgrammedAgent::Supervisor));
    assert_eq!(
        row.title.as_deref(),
        Some("Watching the app"),
        "MEMBERS says it"
    );
    assert_eq!(instance.recent, recent);
    assert!(!instance.stoppable);
    assert_eq!(instance.error, None);
    assert!(instance
        .log
        .as_deref()
        .is_some_and(|log| log.ends_with("supervisor.jsonl")));
}

#[test]
fn a_dead_or_stale_supervisor_is_never_shown_running() {
    let dead = supervisor_instance(&watching(), "SUP1", &[], Liveness::Dead { pid: 77 }).unwrap();
    assert_eq!(dead.state, InstanceState::Stopped);
    assert!(
        dead.title.starts_with("Dead: the supervisor (pid 77)"),
        "{}",
        dead.title
    );
    assert!(dead.error.is_some());
    let stale = Liveness::Stale {
        silent_s: Some(150),
    };
    let stale = supervisor_instance(&watching(), "SUP1", &[], stale).unwrap();
    assert_eq!(stale.state, InstanceState::Stuck);
    assert_eq!(stale.title, "Stale: last checked on the app 2 min ago");
    assert!(stale.error.unwrap().contains("may not be restarted"));
}

#[test]
fn programmed_definitions_fall_back_to_their_preferred_letters() {
    let rows = summaries(&["MRX".to_string()]);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].abbreviation.as_deref(), Some("MRX"));
    assert_eq!(rows[1].abbreviation.as_deref(), Some("SUP"));
    assert!(rows
        .iter()
        .all(|row| row.programmed.is_some() && !row.description.is_empty()));
    assert!(is_reserved("supervisor") && !is_reserved("reviewer"));
}
