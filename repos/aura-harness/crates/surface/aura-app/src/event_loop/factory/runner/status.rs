//! What the HOST tab shows of a repo's runner (its machine, size, state,
//! build and costs) and the QUEUE tab says of it, kept as its polls find
//! them.

use super::super::stall::RunnerLiveness;
use crate::event_loop::programmed::{RunnerFacts, RunnerSays};
use aura_config::MachineSize;
use aura_core_types::PriceRates;
use aura_engine_cloud::provider::{MachineStatus, VmProvider};
use aura_engine_cloud::queue_runner::status::{RunnerState, SpendMeter};
use aura_exec_merge_queue::runner::LinkState;
use aura_ui::host::{format_money, RunnerRow};
use std::time::Instant;

/// One runner's row, as its last poll left it.
pub(super) struct Shown {
    repo: String,
    machine: Option<String>,
    size: Option<MachineSize>,
    state: RunnerState,
    meter: Option<SpendMeter>,
    currency: String,
    since: Instant,
    /// Whether its last start failed
    failed: bool,
    /// Why its last poll couldn't reach it, for the swarm journal
    error: Option<String>,
    /// Why the app stopped it, when the user didn't
    stop_why: Option<String>,
    /// When a poll last reached it, Unix seconds
    heard_at: Option<i64>,
    /// What its supervisor found wrong and does about it, while it does
    trouble: Option<String>,
    /// The build its node runs, once it was linked
    build: Option<RunnerBuild>,
    /// When its machine last came up, Unix milliseconds
    started_ms: Option<u64>,
    /// What became of a build of its that failed probation, until the
    /// hub's build changes
    rejected: Option<String>,
}

/// The build a runner's node runs: the commit its `/health` names, and
/// whether the hub's claim found it on another build than the hub's
/// cloud build (`StartedRunner::outdated`, which the supervisor upgrades).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct RunnerBuild {
    /// The commit it was built from, when its node says
    pub(super) git_sha: Option<String>,
    /// It runs another build than the hub's
    pub(super) outdated: bool,
}

impl RunnerBuild {
    /// Its label on the HOST row, `ours` being this app's commit:
    /// `build 0cc721d3a1e4`, `build 0cc721d3a1e4, not this app's
    /// 2e0123be9d98` while it is behind, or `build unknown` from a node
    /// that doesn't say.
    pub(super) fn label(&self, ours: Option<&str>) -> String {
        let theirs = self.git_sha.as_deref().unwrap_or("unknown");
        if !self.outdated {
            return format!("build {theirs}");
        }
        match ours {
            Some(ours) if ours == theirs => {
                format!("build {theirs}, another binary than this app's")
            }
            Some(ours) => format!("build {theirs}, not this app's {ours}"),
            None => format!("build {theirs}, not this app's"),
        }
    }
}

impl Shown {
    /// A runner of `repo` that isn't up yet.
    pub(super) fn new(repo: String) -> Self {
        Self {
            repo,
            machine: None,
            size: None,
            state: RunnerState::Starting,
            meter: None,
            currency: "eur".to_string(),
            since: Instant::now(),
            failed: false,
            error: None,
            stop_why: None,
            heard_at: None,
            trouble: None,
            build: None,
            started_ms: None,
            rejected: None,
        }
    }

    /// Its node runs `build`; kept until the next link reads it again.
    pub(super) fn built(&mut self, build: RunnerBuild) {
        self.build = Some(build);
    }

    /// The hub's cloud build changed since it was linked: its node runs
    /// another now.
    pub(super) fn fell_behind(&mut self) {
        if let Some(build) = &mut self.build {
            build.outdated = true;
        }
    }

    /// When a poll last reached it, Unix seconds.
    pub(super) const fn heard_at(&self) -> Option<i64> {
        self.heard_at
    }

    /// Its machine, once started.
    pub(super) fn machine(&self) -> Option<String> {
        self.machine.clone()
    }

    /// It came up on `machine` at `size`, priced at `rates`.
    pub(super) fn started(&mut self, machine: String, size: MachineSize, rates: &PriceRates) {
        self.machine = Some(machine);
        self.size = Some(size);
        self.meter = Some(SpendMeter::new(size, rates));
        self.currency.clone_from(&rates.currency);
        self.failed = false;
        self.started_ms = u64::try_from(chrono::Utc::now().timestamp_millis()).ok();
        self.journal("queue_runner_started", None);
    }

    /// Its start failed; it is tried again later.
    pub(super) fn start_failed(&mut self) {
        self.failed = true;
        self.observe(RunnerState::StartFailed);
    }

    /// Its start failed because of `why`.
    pub(super) fn failed_start(&mut self, why: &str) {
        self.journal("queue_runner_start_failed", Some(why));
        self.start_failed();
    }

    /// A poll couldn't reach it because of `error`, or (`None`) reached it.
    pub(super) fn heard(&mut self, error: Option<String>) {
        if error.is_none() {
            self.heard_at = Some(chrono::Utc::now().timestamp());
        }
        if error != self.error {
            self.error = error;
            self.journal("queue_runner_error", self.error.as_deref());
        }
    }

    /// Write `event` with its state and `why` to the swarm journal.
    fn journal(&self, event: &str, why: Option<&str>) {
        let size = self.size.map(|size| size.as_spec());
        let fields = serde_json::json!({
            "repo": self.repo,
            "machine": self.machine,
            "size": size,
            "state": self.state.label(),
            "git_sha": self.build.as_ref().and_then(|build| build.git_sha.as_deref()),
            "why": why.map(crate::app_log::swarm::text),
        });
        crate::app_log::swarm::record(event, fields);
    }

    /// A poll found it in `state`: the time since the last one is billed
    /// at the state it was in then. A runner still not up after a failed
    /// start shows that failure.
    pub(super) fn observe(&mut self, state: RunnerState) {
        if self.state == RunnerState::Stopped {
            return;
        }
        self.bill();
        let was = self.state;
        self.state = match state {
            RunnerState::Starting if self.failed => RunnerState::StartFailed,
            state => state,
        };
        if self.state != was {
            self.journal("queue_runner", self.error.as_deref());
        }
    }

    /// The user stopped it, or (`why`) the app did.
    pub(super) fn stopped(&mut self, why: Option<&str>) {
        self.bill();
        self.state = RunnerState::Stopped;
        self.stop_why = why.map(str::to_string);
        self.trouble = None;
        self.journal("queue_runner", Some(why.unwrap_or("stopped by the user")));
    }

    /// The app starts it again after it stopped it.
    pub(super) fn resumed(&mut self) {
        self.bill();
        self.state = RunnerState::Starting;
        self.failed = false;
        self.stop_why = None;
        self.journal("queue_runner", Some("tried again after a hand-back"));
    }

    /// Its supervisor found it in trouble and says what it does about it
    /// (`note`), or (`None`) found it landing again.
    pub(super) fn troubled(&mut self, note: Option<String>) {
        if note != self.trouble {
            self.trouble = note;
            let why = self.trouble.as_deref().unwrap_or("landing again");
            self.journal("queue_runner_trouble", Some(why));
        }
    }

    /// A build of its failed probation, and `note` says what became of
    /// it; or (`None`) the hub's build changed since.
    pub(super) fn rejected(&mut self, note: Option<String>) {
        if note == self.rejected {
            return;
        }
        if note.is_some() {
            self.journal("queue_runner_build_rejected", note.as_deref());
        }
        self.rejected = note;
    }

    /// Whether it is there to start runs, as its polls found it
    /// ([`super::super::stall`]).
    pub(super) fn liveness(&self) -> RunnerLiveness {
        RunnerLiveness {
            machine: self.machine.clone(),
            state: self.state.label(),
            alive: matches!(
                self.state,
                RunnerState::Landing | RunnerState::Idle | RunnerState::Hibernated
            ),
            hub_lands: matches!(self.state, RunnerState::Fallback | RunnerState::Stopped),
            starting: self.state == RunnerState::Starting,
            heard_at: self.heard_at,
            error: self.error.clone(),
            trouble: self.trouble.clone(),
        }
    }

    /// Whether the app stopped it, not the user.
    pub(super) const fn stopped_by_app(&self) -> bool {
        self.stop_why.is_some()
    }

    /// Whether the user stopped it.
    pub(super) fn is_stopped(&self) -> bool {
        self.state == RunnerState::Stopped
    }

    fn bill(&mut self) {
        let elapsed = self.since.elapsed();
        self.since = Instant::now();
        if let Some(meter) = &mut self.meter {
            meter.record(self.state, elapsed, chrono::Utc::now());
        }
    }

    /// Its HOST row.
    pub(super) fn row(&self) -> RunnerRow {
        let (per_hour, today) = match &self.meter {
            Some(meter) => (
                format!(
                    "{}/h",
                    format_money(self.state.per_hour(meter.cost()), &self.currency)
                ),
                format!("{} today", format_money(meter.today(), &self.currency)),
            ),
            None => (String::new(), String::new()),
        };
        RunnerRow {
            code: String::new(),
            repo: self.repo.clone(),
            machine: self.machine.clone().unwrap_or_default(),
            size: self.size.map(|size| size.as_spec()).unwrap_or_default(),
            state: self.state.label().to_string(),
            build: self.build_label(),
            per_hour,
            today,
        }
    }

    /// Its build as its HOST row shows it; empty before it was linked.
    fn build_label(&self) -> String {
        let label = self
            .build
            .as_ref()
            .map(|build| build.label(crate::git_sha()));
        label.unwrap_or_default()
    }

    /// What the QUEUE tab says of it: where merges are tested and land,
    /// or why they wait and how to land them here instead, then what
    /// became of a build of its that failed probation.
    pub(super) fn line(&self) -> String {
        let line = self.state_line();
        match &self.rejected {
            Some(note) if !self.is_stopped() => format!("{line} {note}"),
            _ => line,
        }
    }

    /// [`Self::line`] but for a rejected build.
    fn state_line(&self) -> String {
        let machine = self.machine.as_deref().unwrap_or_default();
        let here =
            "Stop its merge-runner in AGENTS (/cloud stop-runner) to land them on this computer.";
        if let (Some(trouble), false) = (&self.trouble, self.is_stopped()) {
            return trouble.clone();
        }
        match self.state {
            RunnerState::Starting => {
                "Merges are tested and land on a cloud runner, which is starting; they wait for it."
                    .to_string()
            }
            RunnerState::Landing | RunnerState::Idle => {
                format!("Merges are tested and land on the cloud runner {machine}.")
            }
            RunnerState::Hibernated => format!(
                "Merges are tested and land on the cloud runner {machine}, asleep until the next push."
            ),
            RunnerState::Unreachable => {
                format!("The cloud runner {machine} can't be reached; merges wait for it. {here}")
            }
            RunnerState::StartFailed => {
                format!("The cloud runner can't start; merges wait for its next try. {here}")
            }
            RunnerState::Fallback => {
                "The cloud runner can't be reached; merges land on this computer until it answers."
                    .to_string()
            }
            RunnerState::Stopped => match &self.stop_why {
                Some(why) => format!(
                    "The cloud runner is stopped ({why}); merges land on this computer, and the \
                     runner is tried again later."
                ),
                None => "The cloud runner is stopped; merges land on this computer.".to_string(),
            },
        }
    }
}

impl Shown {
    /// What its programmed agent's instance is made from.
    pub(super) fn facts(&self) -> RunnerFacts {
        RunnerFacts {
            state: self.state,
            machine: self.machine.clone(),
            started_ms: self.started_ms,
            trouble: self.trouble.is_some() && !self.is_stopped(),
            stoppable: !self.is_stopped() || self.stopped_by_app(),
            says: self.says(),
        }
    }

    /// What its member row in MEMBERS says: where merges land, or in red
    /// why they wait, else a build of its that failed probation.
    pub(super) fn says(&self) -> RunnerSays {
        let says = self.state_says();
        match &self.rejected {
            Some(note) if says.error.is_none() && !self.is_stopped() => RunnerSays {
                error: Some(note.clone()),
                ..says
            },
            _ => says,
        }
    }

    /// [`Self::says`] but for a rejected build.
    fn state_says(&self) -> RunnerSays {
        let machine = self.machine.as_deref().unwrap_or("its machine");
        let here = |what: String| RunnerSays {
            title: what,
            error: None,
            busy: false,
        };
        let waits = |why: String| RunnerSays {
            title: "Merges wait".to_string(),
            error: Some(why),
            busy: false,
        };
        if let (Some(trouble), false) = (&self.trouble, self.is_stopped()) {
            return RunnerSays {
                title: format!("Starting {machine} afresh"),
                error: Some(trouble.clone()),
                busy: true,
            };
        }
        match self.state {
            RunnerState::Starting => RunnerSays {
                busy: true,
                ..here("Starting its cloud runner".to_string())
            },
            RunnerState::Landing => RunnerSays {
                busy: true,
                ..here(format!("Landing on {machine}"))
            },
            RunnerState::Idle => here(format!("Ready on {machine}")),
            RunnerState::Hibernated => here(format!("{machine} asleep until the next push")),
            RunnerState::Unreachable => waits(format!("{machine} can't be reached; merges wait")),
            RunnerState::StartFailed => {
                waits("Its cloud runner can't start; merges wait".to_string())
            }
            RunnerState::Fallback => here("On this computer until the runner answers".to_string()),
            RunnerState::Stopped => here(match &self.stop_why {
                Some(why) => format!("On this computer; runner stopped ({why}), tried again later"),
                None => "On this computer; runner stopped".to_string(),
            }),
        }
    }
}

/// The state a poll's `link` answer means: `None` before the runner was
/// up; `busy` when entries wait or run; `asleep` when its machine is.
pub(super) fn state_of(link: Option<LinkState>, busy: bool, asleep: bool) -> RunnerState {
    match link {
        None => RunnerState::Starting,
        Some(LinkState::Stopped) => RunnerState::Stopped,
        Some(LinkState::Unreachable { .. }) => RunnerState::Unreachable,
        Some(LinkState::Fallback) => RunnerState::Fallback,
        Some(LinkState::Runner) if busy => RunnerState::Landing,
        Some(LinkState::Runner) if asleep => RunnerState::Hibernated,
        Some(LinkState::Runner) => RunnerState::Idle,
    }
}

/// Whether boxd lists `machine` asleep; awake when it can't be asked.
pub(super) async fn is_asleep(provider: &dyn VmProvider, machine: &str) -> bool {
    matches!(
        provider.get(machine).await,
        Ok(Some(info)) if matches!(info.status, MachineStatus::Hibernated | MachineStatus::Standby)
    )
}

#[cfg(test)]
mod tests;
