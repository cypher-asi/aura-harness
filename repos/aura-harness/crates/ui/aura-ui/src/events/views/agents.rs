//! Agents, permanent agents and projects, for the Projects list.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Summary of a permanent agent for display in the roster.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDefinitionSummary {
    /// Name agents spawn it by
    pub name: String,
    /// What it does and when to spawn it
    pub description: String,
    /// Its unique abbreviation, always three uppercase letters and the
    /// prefix of its instances' codes (`REN` for `rust-engineer`, whose
    /// instances are `REN1`, `REN2`, …), when known
    #[serde(default)]
    pub abbreviation: Option<String>,
    /// Set on a programmed agent, whose behavior is code: it has no model,
    /// prompt or file to edit, and only the app starts its instances
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub programmed: Option<crate::events::ProgrammedAgent>,
}

/// What started an agent, as its row shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum SpawnedByView {
    /// A step of a workflow's run
    Workflow {
        workflow_id: String,
        run_id: String,
        node_id: String,
    },
}

/// Summary of an agent for display in the Swarm panel.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSummary {
    /// Agent ID (hex encoded)
    pub id: String,
    /// Display name
    pub name: String,
    /// ZNS identifier (e.g., "0://Agent09")
    pub zns_id: String,
    /// Whether this agent is currently active
    pub is_active: bool,
    /// Number of records for this agent
    pub record_count: u64,
    /// Last activity timestamp (HH:MM:SS or date)
    pub last_active: String,
    /// Time of its latest record, in Unix milliseconds
    #[serde(default)]
    pub last_active_ms: Option<u64>,
    /// When it was moved to the Archive, in Unix milliseconds; none for
    /// listed agents
    #[serde(default)]
    pub archived_at_ms: Option<u64>,
    /// Permanent agent this is an instance of
    #[serde(default)]
    pub definition: Option<String>,
    /// How many spawning agents it is nested under (0 for top-level agents)
    #[serde(default)]
    pub depth: usize,
    /// Whether it is working right now: running a turn, a command, or a
    /// task for the agent that spawned it
    #[serde(default)]
    pub running: bool,
    /// Whether it is a run of a benchmark, or works under one
    #[serde(default)]
    pub bench_run: bool,
    /// Id of the project it is in. A project's agents are listed together.
    #[serde(default)]
    pub project_id: Option<String>,
    /// Name of the project it is in
    #[serde(default)]
    pub project: Option<String>,
    /// Whether it is in plan mode: it researches and writes a plan instead
    /// of changing code
    #[serde(default)]
    pub plan_mode: bool,
    /// Short code name, such as `REN36`, unique among the agents and never
    /// changed; shown at the right end of the agent's row
    #[serde(default)]
    pub code: Option<String>,
    /// Short name of the subtask a spawned agent works on, such as
    /// `Fix parser escapes`. `name` already shows it after the code
    /// (`REN36: Fix parser escapes`); kept apart so UIs can style it.
    #[serde(default)]
    pub subtitle: Option<String>,
    /// Title of what its chat is about, such as `Fix parser escapes`; for a
    /// channel member, what it works on. `name` already shows it; kept
    /// apart so a channel can show it under the member's name.
    #[serde(default)]
    pub title: Option<String>,
    /// Why it stopped working, when its last turn or its start failed:
    /// its row shows it in red until a new start or turn begins
    #[serde(default)]
    pub error: Option<String>,
    /// Whether it is starting on a cloud machine of its own, which it
    /// needs before it can work
    #[serde(default)]
    pub starting: bool,
    /// Whether its turn waits for the one already under way on its cloud
    /// machine, which must end before this one starts
    #[serde(default)]
    pub waiting: bool,
    /// Whether Aura is reconnecting to the turn running on its cloud
    /// machine, as it does after a restart
    #[serde(default)]
    pub reconnecting: bool,
    /// Whether the model refused its sign-in and it waits, its work kept,
    /// for one that works: a later model call that works, or the user
    /// signing in again
    #[serde(default)]
    pub waiting_for_sign_in: bool,
    /// Whether a plan or credit limit holds it, its work kept, until the
    /// limit resets or a model call works again
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held_on_plan_limit: bool,
    /// Whether the app holds it to try again later: on a plan limit, a
    /// refused sign-in, or a failed turn or start. Its menu's Retry lets
    /// the hold go now (`UiEvent::RetryAgent`)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
    /// The linked plan account a refused sign-in or a plan limit holds it
    /// on (`Claude Max, ann@example.com`), or `account unknown` when the
    /// error named none; set only while it is held
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_account: Option<String>,
    /// The step its start on a cloud machine, its reconnect or its node's
    /// update has got to: the same steps its chat's console shows
    #[serde(default)]
    pub start_step: Option<StartStep>,
    /// Why the hub couldn't bring its cloud node up to the hub's build:
    /// its turns run without the commit tools until a later update works,
    /// and its row says so in red
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_failed: Option<String>,
    /// What started it, when not the user or its parent: a workflow's step
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spawned_by: Option<SpawnedByView>,
    /// How much its cloud machine's disk has free while that is low
    /// ("6.2 GiB free of 98.0 GiB"): its builds may soon fail, and its row
    /// warns of it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low_disk: Option<String>,
    /// Set while a channel member's unshipped work is at risk: changes no
    /// confirmed checkpoint covers for too long, or its checkpoints keep
    /// failing ("work at risk: 2 commit(s), 3 file(s) unsaved, ..."); its
    /// row warns of it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_at_risk: Option<String>,
    /// Set while its Claude plan's limit is reached and its `claude/*`
    /// calls continue on their aura-gateway twins, billed to zOS, until the
    /// plan resets: what its row says of it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_fallback: Option<String>,
    /// Whether it ever had a cloud machine of its own. An archived
    /// member's machine is gone, and its row still shows the cloud.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cloud_machine: bool,
    /// Set on a programmed agent's instance, listed in a channel's MEMBERS
    /// after its agents (`id` is [`ProgrammedAgent::row_id`]): it has no
    /// chat, and `title` and `error` say how it stands
    ///
    /// [`ProgrammedAgent::row_id`]: crate::events::ProgrammedAgent::row_id
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<crate::events::ProgrammedAgent>,
    /// Where it works: its repo and branch and its folder, filled for
    /// channel members by the channels list
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<crate::workspace::WorkspaceView>,
    /// The task handed to it that it works on, for a channel member: its
    /// title and what was asked, filled by the channels list
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<crate::member_card::MemberTaskView>,
    /// Where the software factory is with its work, for a channel member
    /// in the factory: filled by the channels list
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub factory: Option<MemberFactoryView>,
}

/// Where the software factory is with a member's work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FactoryStage {
    /// A task came; its work is about to plan
    Assigned,
    /// It writes a plan
    Planning,
    /// Its plan waits for the user's review (`/plan`)
    Reviewing,
    /// It builds the plan it wrote
    Building,
    /// It ships what it built
    Shipping,
}

impl FactoryStage {
    /// What a row calls it: `planning`.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Assigned => "assigned",
            Self::Planning => "planning",
            Self::Reviewing => "reviewing",
            Self::Building => "building",
            Self::Shipping => "shipping",
        }
    }
}

/// A member's place in the software factory, and how far its plan is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberFactoryView {
    pub stage: FactoryStage,
    /// `(done, total)` steps of the plan it builds, when the hub follows
    /// it (a cloud member's); `None` leaves it to the member's todos
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<(usize, usize)>,
    /// How far the step under way is, from its finished sub-work
    /// ([`crate::events::StepShare`]); `None` while it has none
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<crate::events::StepShare>,
}

/// The step an agent's start on its cloud machine, its reconnect to it, or
/// an update of its node is at.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartStep {
    /// What is under way (`Starting`, `Reconnecting`, `Updating`); none
    /// reads as a start
    #[serde(default)]
    pub title: String,
    /// How far the step has got, in percent, when it says
    #[serde(default)]
    pub percent: Option<u8>,
    /// What the step does (`Preparing project snapshot`)
    pub label: String,
    /// Its place in the start's plan, from 1
    pub index: usize,
    /// How many steps the plan has
    pub total: usize,
    /// When it began, in Unix milliseconds
    pub since_ms: u64,
}

impl AgentSummary {
    /// Key of the project it is listed in: the project's id, or its own id
    /// when it has none.
    #[must_use]
    pub fn project_key(&self) -> &str {
        self.project_id.as_deref().unwrap_or(&self.id)
    }
}

/// Whether `agents[index]` is the first agent of its project, in a list
/// that lists each project's agents together. An agent without a project
/// starts one of its own unless it was spawned.
#[must_use]
pub fn starts_project(agents: &[AgentSummary], index: usize) -> bool {
    let agent = &agents[index];
    match &agent.project_id {
        Some(id) => index == 0 || agents[index - 1].project_id.as_ref() != Some(id),
        None => agent.depth == 0,
    }
}

/// Where the projects with no agent in `agents`, every one of theirs
/// being archived, go among the projects of `agents`: for each,
/// the index of the agent it goes before (`agents.len()` for the end) and
/// its index in `projects`, in list order. Each keeps its place: as many
/// projects of `agents` come before it as come before it in `projects`,
/// however those were reordered since.
#[must_use]
pub fn empty_projects(projects: &[ProjectSummary], agents: &[AgentSummary]) -> Vec<(usize, usize)> {
    let starts: Vec<usize> = (0..agents.len())
        .filter(|&i| starts_project(agents, i))
        .collect();
    let shown = |project: &ProjectSummary| agents.iter().any(|a| a.project_key() == project.id);
    let mut above = 0;
    let mut out = Vec::new();
    for (at, project) in projects.iter().enumerate() {
        if shown(project) {
            above += 1;
        } else {
            let before = starts.get(above).copied().unwrap_or(agents.len());
            out.push((before, at));
        }
    }
    out
}

/// A project of the projects list: a folder its agents work in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSummary {
    /// Project id
    pub id: String,
    /// What it is called: its folder's name
    pub name: String,
    /// Full path of its folder
    pub folder: String,
    /// Whether the folder is still there
    pub folder_exists: bool,
    /// When it was made, in local time
    pub created: String,
    /// How many of its agents are listed
    pub listed_agents: usize,
    /// How many of its agents sit in the Archive
    pub archived_agents: usize,
}

/// The project the session opened for the folder a `CreateProject`
/// named: that folder's own, or a listed one whose folder holds it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProjectOpened {
    /// The folder, as the event named it
    pub folder: PathBuf,
    /// Project id
    pub project_id: String,
    /// Whether the project was put on the list now: made, or brought back
    pub new: bool,
}

/// A short line of what an agent is doing, written by the title model
/// for one live step. The members row shows it while that step is still
/// the one under way.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NowLine {
    /// Agent the line is about (hex id)
    pub agent_id: String,
    /// The tool use id the line names
    pub step: String,
    /// The line, a few words
    pub line: String,
}
