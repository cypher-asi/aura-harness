//! The software factory's flow for an agent given a task in a channel:
//! plan, then build the plan, then ship it, with no one in between.
//!
//! ```text
//! assignment ─> Assigned ─its work starts─> Planning ─plan written─> Building
//! or typed task                                │                        │
//!                      asked instead (no plan) ┘          done, pushed? ┤
//!                                                     yes: done   no: Shipping
//!                                                                 (asked to git_ship)
//! ```
//!
//! Work handed out with `/plan` is plan-only ([`review`]): its plan stops
//! at `Reviewing` until the user proceeds, and is built only then.
//!
//! The stages are pure state here; the event loop applies them
//! (see `super::hooks`). "Plan written" means the turn itself ran
//! `create_plan`, so a plan from an earlier task is never taken for this
//! one's, and a rewrite of the same plan file counts. A failed or stopped
//! turn leaves the flow, as the work it was in is given up; one that was
//! planning says so, so its agent leaves plan mode. A turn that finishes
//! a task handed out to its agent ([`Flows::hand_out`]), as it shipped
//! or its planning found nothing to plan, marks the agent finished, which
//! the loop takes as the turn settles to archive a channel member
//! ([`Flows::take_finished`]). A typed task never does: the user is
//! working with that member. A `task` sub-agent whose final report
//! reached its parent is marked finished the same way
//! ([`Flows::report_delivered`]), and new work for it takes that back
//! ([`Flows::work_came`]).
//!
//! The stages outlive the app: they are saved with the inbox and put back
//! when it starts ([`super::saved`]). [`Flows::records`] and
//! [`Flows::restore`] are that boundary.

use aura_core_types::AgentId;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicU64;
use std::sync::{Mutex, MutexGuard, PoisonError};

mod entry;
mod finished;
mod review;
pub(crate) use review::{Review, ReviewMark, ReviewedPlan};

/// Where an agent is in the flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// A task came; the work it starts plans.
    Assigned,
    /// Its turns run in plan mode until one writes a plan.
    Planning,
    /// Its plan, plan-only work's, waits in plan mode for the user's
    /// review ([`review`]).
    Reviewing,
    /// Its turn builds the plan it wrote.
    Building,
    /// It was asked to ship what it built.
    Shipping,
}

/// How an agent's turn ended, as far as the flow cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TurnEnd<'a> {
    /// It ended well (not failed or stopped)
    pub ok: bool,
    /// The plan the turn wrote with `create_plan`, if it did
    pub wrote_plan: Option<&'a str>,
    /// The turn pushed its work or `git_ship` explicitly reported a clean no-op.
    pub shipped: bool,
    /// The turn's reply asks the user something: a planning turn that
    /// writes no plan waits for the answer only then
    pub asked: bool,
}

/// A turn that plans its agent's task ([`Flows::begin`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Planning {
    /// The task's planning starts with this turn.
    Starts,
    /// An earlier turn of the task asked a question instead of planning;
    /// this one plans on.
    GoesOn,
}

/// What the loop does after the turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Next {
    /// Nothing more: answer what the turn was asked, as always.
    Normal,
    /// The flow was left while planning: back out of plan mode, then
    /// answer (or give up) as always.
    LeftPlanning,
    /// Build the plan at this path next; the answer waits for the build.
    Build(String),
    /// The plan at this path waits for the user's review; the answer
    /// waits for its build, or its cancel.
    AwaitReview(String),
    /// Ask the agent to ship; the answer waits for that turn.
    AskToShip,
}

impl Next {
    /// Whether the turn's answer waits for a later turn of the flow.
    pub(crate) const fn defers_answer(&self) -> bool {
        matches!(
            self,
            Self::Build(_) | Self::AwaitReview(_) | Self::AskToShip
        )
    }
}

/// The stage after a turn of an agent at `stage` ended as `end`, and what
/// to do next.
pub(crate) fn advance(stage: Option<Stage>, end: TurnEnd<'_>) -> (Option<Stage>, Next) {
    match (stage, end.ok) {
        (None, _) => (None, Next::Normal),
        // The turn that ended was not the task's: it still waits.
        (Some(Stage::Assigned), _) => (Some(Stage::Assigned), Next::Normal),
        (Some(Stage::Planning), false) => (None, Next::LeftPlanning),
        (Some(_), false) => (None, Next::Normal),
        (Some(Stage::Planning), true) => match end.wrote_plan {
            Some(plan) => (Some(Stage::Building), Next::Build(plan.to_string())),
            // It pushed: the task is done, plan or not.
            None if end.shipped => (None, Next::LeftPlanning),
            // It asked instead of planning: its answer is the question,
            // and the reply comes back to a turn still planning.
            None if end.asked => (Some(Stage::Planning), Next::Normal),
            // It finished without a plan and without a question: the
            // task needed none. The flow ends and plan mode with it, so
            // the agent isn't left planning a task that is done.
            None => (None, Next::LeftPlanning),
        },
        (Some(Stage::Building), true) if end.shipped => (None, Next::Normal),
        (Some(Stage::Building), true) => (Some(Stage::Shipping), Next::AskToShip),
        (Some(Stage::Shipping), true) => (None, Next::Normal),
        // Only plan-only work reviews; without its mark it waits on.
        (Some(Stage::Reviewing), _) => (Some(Stage::Reviewing), Next::Normal),
    }
}

/// Whether a turn of an agent at `stage` that ended as `end` finished its
/// task: what it built is shipped, or its planning found nothing to plan
/// and its answer is the work. A failed turn, a question, or a build that
/// ends unshipped (its ship refused, or its node can't ship yet) leaves
/// the task open.
const fn finishes(stage: Option<Stage>, end: &TurnEnd<'_>) -> bool {
    match (stage, end.ok) {
        (Some(Stage::Planning), true) => end.wrote_plan.is_none() && (end.shipped || !end.asked),
        (Some(Stage::Building | Stage::Shipping), true) => end.shipped,
        _ => false,
    }
}

/// Every agent's stage. Agents not in the flow have none.
#[derive(Debug, Default)]
pub(crate) struct Flows {
    stages: Mutex<HashMap<AgentId, Stage>>,
    /// The text each agent's latest turn was started with, which finds
    /// where that turn starts in its conversation.
    prompts: Mutex<HashMap<AgentId, String>>,
    /// The plan each building agent builds
    plans: Mutex<HashMap<AgentId, String>>,
    /// Agents whose cut-off factory work a restore queued again, until
    /// their next turn starts
    resumed: Mutex<HashSet<AgentId>>,
    /// Agents whose task in the flow was handed out to them
    /// ([`Flows::hand_out`])
    handed_out: Mutex<HashSet<AgentId>>,
    /// Agents whose latest turn finished a task handed out to them
    /// ([`finishes`]), until the loop takes it ([`Flows::take_finished`])
    /// as the turn settles
    finished: Mutex<HashMap<AgentId, finished::Completion>>,
    /// The agents of `finished` that are `task` sub-agents whose report
    /// reached their parent ([`Flows::report_delivered`])
    reported: Mutex<HashSet<AgentId>>,
    next_check: AtomicU64,
    /// The plan each cloud member builds, with its steps' progress, for
    /// its plan row ([`super::plan_row`])
    pub(crate) progress: super::plan_row::PlanProgress,
    /// The finished sub-work of the step under way of each member's
    /// plan ([`super::step_work`])
    pub(crate) step_work: super::step_work::StepWork,
    /// The review of each member's plan-only work ([`review`])
    reviews: Mutex<HashMap<AgentId, ReviewMark>>,
    /// Goes up on each change of a review, for the UI to follow
    review_generation: AtomicU64,
    /// The generation the UI was last sent, and the channels it was
    /// sent reviews of then
    review_sent: AtomicU64,
    review_channels: Mutex<HashSet<String>>,
}

/// One agent's place in the flow, as it is saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FlowRecord {
    pub agent: AgentId,
    pub stage: Stage,
    /// The plan it builds, while building or shipping
    pub plan: Option<String>,
    /// The text its latest turn started with
    pub prompt: Option<String>,
    /// Factory work of its stage is in flight or queued, and only the
    /// factory can start it again: a planning turn under way, the build,
    /// the ship
    pub pending: bool,
    /// Its task was handed out to it ([`Flows::hand_out`])
    pub handed_out: bool,
    /// Its plan-only work's review, if it has one
    pub review: Option<ReviewMark>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Flows {
    fn stages(&self) -> MutexGuard<'_, HashMap<AgentId, Stage>> {
        locked(&self.stages)
    }

    /// `agent`'s turn starts with `prompt`. A restored agent's work runs
    /// again: it is no longer the restore's to start.
    pub(crate) fn note_prompt(&self, agent: AgentId, prompt: &str) {
        locked(&self.prompts).insert(agent, prompt.to_string());
        locked(&self.resumed).remove(&agent);
    }

    /// `agent`'s turn starts without a prompt of its own (a plan's build).
    pub(crate) fn note_started(&self, agent: AgentId) {
        locked(&self.resumed).remove(&agent);
    }

    /// The text `agent`'s latest turn started with, if known.
    pub(crate) fn prompt_of(&self, agent: AgentId) -> Option<String> {
        locked(&self.prompts).get(&agent).cloned()
    }

    /// Whether a restore queued `agent`'s cut-off factory work again and
    /// it hasn't started yet. A turn resumed on reopen skips such an
    /// agent: its work is queued already.
    pub(crate) fn resumes_after_restart(&self, agent: AgentId) -> bool {
        locked(&self.resumed).contains(&agent)
    }

    /// Where `agent` is in the flow; `None` when it isn't in it.
    pub(crate) fn stage_of(&self, agent: AgentId) -> Option<Stage> {
        self.stages().get(&agent).copied()
    }

    /// The plan `agent` builds, while building or shipping.
    pub(crate) fn plan_of(&self, agent: AgentId) -> Option<String> {
        locked(&self.plans).get(&agent).cloned()
    }

    /// Every agent's place in the flow, oldest id first; `running` says
    /// whether an agent has a turn under way.
    pub(crate) fn records(&self, running: impl Fn(AgentId) -> bool) -> Vec<FlowRecord> {
        let stages: Vec<(AgentId, Stage)> = self.stages().iter().map(|(a, s)| (*a, *s)).collect();
        let resumed = locked(&self.resumed).clone();
        let handed_out = locked(&self.handed_out).clone();
        let mut records: Vec<FlowRecord> = stages
            .into_iter()
            .map(|(agent, stage)| FlowRecord {
                agent,
                stage,
                plan: self.plan_of(agent),
                prompt: self.prompt_of(agent),
                pending: match stage {
                    Stage::Assigned | Stage::Reviewing => false,
                    Stage::Planning => running(agent) || resumed.contains(&agent),
                    Stage::Building | Stage::Shipping => true,
                },
                handed_out: handed_out.contains(&agent),
                review: self.review_of(agent),
            })
            .collect();
        records.sort_by_cached_key(|record| record.agent.to_hex());
        records
    }

    /// Put `records` back, as the app starts. Those whose work is
    /// `pending` are marked resumed until their next turn starts.
    pub(crate) fn restore(&self, records: &[FlowRecord]) {
        for record in records {
            self.stages().insert(record.agent, record.stage);
            if let Some(plan) = &record.plan {
                locked(&self.plans).insert(record.agent, plan.clone());
            }
            if let Some(prompt) = &record.prompt {
                locked(&self.prompts).insert(record.agent, prompt.clone());
            }
            if record.pending {
                locked(&self.resumed).insert(record.agent);
            }
            if record.handed_out {
                locked(&self.handed_out).insert(record.agent);
            }
            if let Some(review) = &record.review {
                self.restore_review(record.agent, review.clone());
            }
        }
    }

    /// Forget every stage, as a new process starts.
    #[cfg(test)]
    pub(crate) fn forget_all(&self) {
        self.stages().clear();
        locked(&self.prompts).clear();
        locked(&self.plans).clear();
        locked(&self.resumed).clear();
        locked(&self.handed_out).clear();
        locked(&self.finished).clear();
        locked(&self.reported).clear();
        locked(&self.reviews).clear();
        self.progress.forget_all();
    }

    /// `agent` got a new task: the work it starts plans first.
    pub(crate) fn assign(&self, agent: AgentId) {
        self.stages().insert(agent, Stage::Assigned);
        locked(&self.handed_out).remove(&agent);
        self.take_finished(agent);
    }

    /// `agent` got a new task handed out to it, by its coordinator or as
    /// the planner a channel started: as [`Flows::assign`], and the turn
    /// that finishes it marks the agent finished.
    pub(crate) fn hand_out(&self, agent: AgentId) {
        self.assign(agent);
        locked(&self.handed_out).insert(agent);
    }

    /// `agent`'s work starts: a task waiting for it plans now. Returns
    /// how this turn plans, or `None` when it doesn't.
    pub(crate) fn begin(&self, agent: AgentId) -> Option<Planning> {
        let mut stages = self.stages();
        match stages.get_mut(&agent) {
            Some(stage @ Stage::Assigned) => {
                *stage = Stage::Planning;
                Some(Planning::Starts)
            }
            Some(Stage::Planning) => Some(Planning::GoesOn),
            // A plan under review is revised: the new one goes back to it.
            Some(stage @ Stage::Reviewing) => {
                *stage = Stage::Planning;
                self.review_changed();
                Some(Planning::GoesOn)
            }
            _ => None,
        }
    }

    /// `agent`'s task goes on to its build without a plan written: it was
    /// asked to implement, or started to, while it planned. Its build turn
    /// is then shipped and reported as a planned one is. Returns whether
    /// it was planning, or its plan waited for review: asked in its own
    /// chat, the user said go.
    pub(crate) fn build_unplanned(&self, agent: AgentId) -> bool {
        let mut stages = self.stages();
        match stages.get_mut(&agent) {
            Some(stage @ (Stage::Assigned | Stage::Planning | Stage::Reviewing)) => {
                *stage = Stage::Building;
                drop(stages);
                self.drop_review(agent);
                true
            }
            _ => false,
        }
    }

    /// Whether `agent`'s task is being planned: the plan its turn writes
    /// is built right after, unasked, unless it waits for review.
    pub(crate) fn plans(&self, agent: AgentId) -> bool {
        self.stage(agent) == Some(Stage::Planning)
    }

    /// `agent`'s stage, if it is in the flow.
    pub(crate) fn stage(&self, agent: AgentId) -> Option<Stage> {
        self.stages().get(&agent).copied()
    }

    /// `agent` leaves the flow (its build could not start).
    pub(crate) fn leave(&self, agent: AgentId) {
        self.stages().remove(&agent);
        self.forget_extras(agent);
    }

    fn forget_extras(&self, agent: AgentId) {
        locked(&self.plans).remove(&agent);
        locked(&self.resumed).remove(&agent);
        locked(&self.handed_out).remove(&agent);
        self.drop_review(agent);
    }

    /// Record that `agent`'s turn ended as `end`; returns what to do next.
    pub(crate) fn turn_ended(&self, agent: AgentId, end: TurnEnd<'_>) -> Next {
        let (stage, next) = {
            let mut stages = self.stages();
            let before = stages.remove(&agent);
            let review = self.review_at(agent);
            if review.is_some() {
                self.review_changed();
            }
            let (stage, next) = review::advance_reviewed(before, end, review.as_ref());
            let done = finishes(before, &end) && stage.is_none();
            if done && locked(&self.handed_out).contains(&agent) {
                locked(&self.finished).insert(agent, finished::Completion::Fresh);
            }
            if let Some(stage) = stage {
                stages.insert(agent, stage);
            }
            (stage, next)
        };
        match (&stage, &next) {
            (_, Next::Build(plan)) => {
                locked(&self.plans).insert(agent, plan.clone());
                self.drop_review(agent);
            }
            (_, Next::AwaitReview(_)) => self.await_review(agent),
            (None, _) => self.forget_extras(agent),
            _ => {}
        }
        next
    }
}

#[cfg(test)]
mod tests;
