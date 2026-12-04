//! Programmed agents (`docs/programmed-agents.md`): permanent agents
//! whose behavior is code, here the merge leader, the merge runners and
//! the desktop's supervisor. This module keeps their running instances,
//! one table for AGENTS and for the rows each channel's MEMBERS lists
//! after its agents.
//!
//! # Invariants
//!
//! - An instance exists only while something runs: a merge leader once
//!   its repo's queue was first published in this run, a merge runner
//!   once its leader reported its lane, the supervisor when one started
//!   this run of the app.
//! - Instances are read-only views: they are built from the hub's copy
//!   of a queue and its runner hook's status, never stored, and change
//!   nothing in the queue. Stop goes through the hook, which keeps the
//!   queue's one landing owner.
//! - A code is its definition's abbreviation and a number: runners are
//!   numbered in the order their queues are first published, from 1,
//!   and a number is not given twice in a run; the supervisor is 1.

mod definitions;
mod lanes;
pub(crate) mod runner;
pub(crate) mod supervisor;

pub(crate) use definitions::{is_reserved, names, summaries};
pub(crate) use runner::{RunnerFacts, RunnerSays};

use aura_ui::events::{
    AgentSummary, InstanceEvent, InstancePlace, InstanceState, MergeQueueView, ProgrammedAgent,
    ProgrammedInstance, UiCommand,
};
use runner::RunnerStatus;
use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use supervisor::Supervisor;

/// The instances, and the abbreviations their codes start with.
static TABLE: Mutex<Table> = Mutex::new(Table {
    prefixes: Vec::new(),
    runners: Vec::new(),
    lanes: Vec::new(),
    supervisor_recent: Vec::new(),
});

struct Table {
    /// Each programmed agent's abbreviation, as the registry reserved it
    prefixes: Vec<(ProgrammedAgent, String)>,
    /// The merge leaders, in the order their queues were first published
    runners: Vec<RunnerSlot>,
    /// Their lanes' merge runners, in the order each was first reported
    lanes: Vec<LaneSlot>,
    /// What the supervisor did lately, from the journal
    supervisor_recent: Vec<InstanceEvent>,
}

struct RunnerSlot {
    number: usize,
    instance: ProgrammedInstance,
    /// Its MEMBERS row in each channel on its repo
    rows: BTreeMap<String, AgentSummary>,
}

struct LaneSlot {
    number: usize,
    instance: ProgrammedInstance,
}

impl Table {
    fn prefix(&self, agent: ProgrammedAgent) -> String {
        self.prefixes
            .iter()
            .find(|(known, _)| *known == agent)
            .map_or_else(
                || agent.preferred_abbreviation().to_string(),
                |(_, prefix)| prefix.clone(),
            )
    }

    fn runner_code(&self, number: usize) -> String {
        format!("{}{number}", self.prefix(ProgrammedAgent::MergeLeader))
    }

    fn lane_code(&self, number: usize) -> String {
        format!("{}{number}", self.prefix(ProgrammedAgent::MergeRunner))
    }

    /// Keep the lanes `leader`'s queue `view` names, a new one numbered
    /// next and started at `now_ms`; whether any changed.
    fn set_lanes(
        &mut self,
        leader: &ProgrammedInstance,
        view: &MergeQueueView,
        now_ms: u64,
    ) -> bool {
        let mut changed = false;
        for mut lane in lanes::lane_instances(leader, view) {
            if let Some(slot) = self.lanes.iter_mut().find(|s| s.instance.key == lane.key) {
                lane.started_ms = slot.instance.started_ms;
                changed |= slot.instance != lane;
                slot.instance = lane;
                continue;
            }
            let number = self.lanes.iter().map(|slot| slot.number).max().unwrap_or(0) + 1;
            lane.started_ms = Some(now_ms);
            self.lanes.push(LaneSlot {
                number,
                instance: lane,
            });
            changed = true;
        }
        changed
    }

    fn supervisor(&self, seen: &Supervisor) -> Option<ProgrammedInstance> {
        let code = format!("{}1", self.prefix(ProgrammedAgent::Supervisor));
        supervisor_instance(seen, &code, &self.supervisor_recent)
    }
}

fn table() -> std::sync::MutexGuard<'static, Table> {
    TABLE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The programmed agents' abbreviations are `prefixes`, in
/// [`ProgrammedAgent::ALL`] order, as the registry reserved them.
pub(crate) fn set_prefixes(prefixes: &[String]) {
    table().prefixes = ProgrammedAgent::ALL
        .into_iter()
        .zip(prefixes.iter().cloned())
        .collect();
}

/// Every running instance: the merge leaders, their lanes' merge
/// runners, then the supervisor.
pub(crate) fn all() -> Vec<ProgrammedInstance> {
    all_with(supervisor::seen())
}

fn all_with(seen: &Supervisor) -> Vec<ProgrammedInstance> {
    let table = table();
    let runners = table.runners.iter().map(|slot| ProgrammedInstance {
        code: table.runner_code(slot.number),
        ..slot.instance.clone()
    });
    let lanes = table.lanes.iter().map(|slot| ProgrammedInstance {
        code: table.lane_code(slot.number),
        ..slot.instance.clone()
    });
    runners.chain(lanes).chain(table.supervisor(seen)).collect()
}

/// The rows channel `channel_id`'s MEMBERS lists after its agents: its
/// repo's merge runner, then the supervisor.
pub(crate) fn member_rows(channel_id: &str) -> Vec<AgentSummary> {
    member_rows_with(channel_id, supervisor::seen())
}

fn member_rows_with(channel_id: &str, seen: &Supervisor) -> Vec<AgentSummary> {
    let table = table();
    let runner = table.runners.iter().find_map(|slot| {
        let row = slot.rows.get(channel_id)?;
        Some(AgentSummary {
            code: Some(table.runner_code(slot.number)),
            ..row.clone()
        })
    });
    let supervisor = table.supervisor(seen).map(|instance| {
        let status = RunnerStatus {
            title: instance.title.clone(),
            error: None,
            busy: false,
        };
        member_row(&instance, channel_id, status)
    });
    runner.into_iter().chain(supervisor).collect()
}

/// The code of the merge runner of the repo kept by `key`, once its
/// queue was published.
pub(crate) fn code_of(key: &str) -> Option<String> {
    let table = table();
    let slot = table.runners.iter().find(|slot| slot.instance.key == key)?;
    Some(table.runner_code(slot.number))
}

/// What a repo's queue publishes of its merge runner.
pub(crate) struct RunnerUpdate {
    /// The repo's common dir
    pub(crate) key: String,
    /// The repo's name
    pub(crate) label: String,
    /// What its cloud runner's hook saw, when it has one
    pub(crate) facts: Option<RunnerFacts>,
}

/// What [`set_runner`] changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Changed {
    /// A MEMBERS row
    pub(crate) members: bool,
    /// The instance AGENTS shows
    pub(crate) instance: bool,
}

/// Keep the merge runner `update` names, for its queue's `views` (each
/// channel on the repo's) at `now_ms`; what changed.
pub(crate) fn set_runner(
    update: &RunnerUpdate,
    views: &[(String, MergeQueueView)],
    now_ms: u64,
) -> Changed {
    let now = i64::try_from(now_ms / 1000).unwrap_or(i64::MAX);
    let says = update.facts.as_ref().map(|facts| &facts.says);
    let mut table = table();
    let at = slot_of(&mut table, update, now_ms);
    let slot = &mut table.runners[at];
    let instance = next_instance(&slot.instance, update, views, now_ms);
    let mut members = false;
    for (channel_id, view) in views {
        let row = member_row(
            &instance,
            channel_id,
            runner::runner_status(view, says, now),
        );
        members |= slot.rows.insert(channel_id.clone(), row.clone()) != Some(row);
    }
    let mut changed = Changed {
        members,
        instance: instance != slot.instance,
    };
    slot.instance = instance.clone();
    if let Some((_, view)) = views.first() {
        let leader = ProgrammedInstance {
            code: table.runner_code(table.runners[at].number),
            ..instance
        };
        changed.instance |= table.set_lanes(&leader, view, now_ms);
    }
    changed
}

/// The index of the runner slot of `update`'s repo, made now with the
/// next number when its queue is published the first time.
fn slot_of(table: &mut Table, update: &RunnerUpdate, now_ms: u64) -> usize {
    let known = table.runners.iter();
    if let Some(at) = known
        .clone()
        .position(|slot| slot.instance.key == update.key)
    {
        return at;
    }
    let number = known.map(|slot| slot.number).max().unwrap_or(0) + 1;
    let mut instance =
        ProgrammedInstance::new(ProgrammedAgent::MergeLeader, "", &update.key, &update.label);
    instance.started_ms = Some(now_ms);
    table.runners.push(RunnerSlot {
        number,
        instance,
        rows: BTreeMap::new(),
    });
    table.runners.len() - 1
}

/// The runner instance `was` becomes for `update` and its queue's
/// `views` at `now_ms`: a change of state goes into its RECENT.
fn next_instance(
    was: &ProgrammedInstance,
    update: &RunnerUpdate,
    views: &[(String, MergeQueueView)],
    now_ms: u64,
) -> ProgrammedInstance {
    let now = i64::try_from(now_ms / 1000).unwrap_or(i64::MAX);
    let facts = update.facts.as_ref();
    let mut instance = was.clone();
    if let Some((_, view)) = views.first() {
        let status = runner::runner_status(view, facts.map(|facts| &facts.says), now);
        let (state, place) = runner::runner_state(facts, view, now);
        if state != instance.state {
            let what = status.error.as_deref().unwrap_or(&status.title);
            instance.recent.push(InstanceEvent {
                at_ms: now_ms,
                text: format!("{}: {what}", state.label()),
            });
            let extra = instance.recent.len().saturating_sub(supervisor::RECENT);
            instance.recent.drain(..extra);
        }
        instance.state = state;
        instance.place = place;
        instance.title = status.title;
        instance.error = status.error;
    }
    if let Some(started) = facts.and_then(|facts| facts.started_ms) {
        instance.started_ms = Some(started);
    }
    instance.label.clone_from(&update.label);
    instance.stoppable = facts.is_some_and(|facts| facts.stoppable);
    instance.log = journal_path();
    instance.channels = views.iter().map(|(channel, _)| channel.clone()).collect();
    instance
}

/// [`set_runner`] now, sending AGENTS the instances when the runner's
/// changed; whether a MEMBERS row changed.
pub(crate) async fn publish_runner(
    commands: &tokio::sync::mpsc::Sender<UiCommand>,
    update: &RunnerUpdate,
    views: &[(String, MergeQueueView)],
) -> bool {
    let now_ms = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or(0);
    let changed = set_runner(update, views, now_ms);
    if changed.instance {
        // The UI closed when this fails: nothing is left to show it to.
        let _ = commands
            .send(UiCommand::SetProgrammedInstances(all()))
            .await;
    }
    changed.members
}

/// Read what the supervisor did lately from the journal, when one
/// started this run.
pub(crate) async fn load_supervisor_recent() {
    if !supervisor::seen().on {
        return;
    }
    let Some(path) = journal_path() else {
        return;
    };
    let recent = tokio::task::spawn_blocking(move || supervisor::read_recent(path.as_ref()))
        .await
        .unwrap_or_default();
    table().supervisor_recent = recent;
}

/// Stop the instance with `code`; what to tell the user.
pub(crate) async fn stop(code: &str) -> String {
    let key = {
        let table = table();
        table
            .runners
            .iter()
            .find(|slot| table.runner_code(slot.number) == code)
            .map(|slot| slot.instance.key.clone())
    };
    let Some(key) = key else {
        return format!("{code} isn't a programmed agent that can be stopped.");
    };
    crate::event_loop::factory::runner::stop_repo(&key)
        .await
        .unwrap_or_else(|| {
            format!("{code} has no cloud runner to stop; its merges land on this computer.")
        })
}

/// The swarm journal's path, where the programmed agents' records are.
fn journal_path() -> Option<String> {
    let home = aura_config::AuraHome::resolve().ok()?;
    Some(
        crate::app_log::swarm::journal_path(&home.path)
            .display()
            .to_string(),
    )
}

/// The supervisor's instance with `code` for what it told this run
/// (`seen`) and its `recent` records; none when no supervisor started
/// this run.
fn supervisor_instance(
    seen: &Supervisor,
    code: &str,
    recent: &[InstanceEvent],
) -> Option<ProgrammedInstance> {
    if !seen.on {
        return None;
    }
    let mut instance =
        ProgrammedInstance::new(ProgrammedAgent::Supervisor, code, "app", "desktop app");
    instance.state = InstanceState::Running;
    instance.place = InstancePlace::Local;
    instance.started_ms = seen
        .started_ms
        .or_else(|| seen.last.as_ref().map(|(_, at)| *at));
    instance.title = supervisor::title(seen);
    instance.recent = recent.to_vec();
    instance.log = journal_path();
    Some(instance)
}

/// The MEMBERS row of `instance` in channel `channel_id`, saying `status`.
fn member_row(
    instance: &ProgrammedInstance,
    channel_id: &str,
    status: RunnerStatus,
) -> AgentSummary {
    let agent = instance.agent;
    AgentSummary {
        id: agent.row_id(channel_id),
        name: agent.name().to_string(),
        definition: Some(agent.name().to_string()),
        code: Some(instance.code.clone()),
        title: Some(status.title),
        error: status.error,
        running: status.busy,
        system: Some(agent),
        ..AgentSummary::default()
    }
}

#[cfg(test)]
mod tests;
