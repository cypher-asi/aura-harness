//! What the HOST tab shows of a repo's runner (its machine, size, state
//! and costs) and the QUEUE tab says of it, kept as its polls find them.

use crate::event_loop::channels::system::RunnerSays;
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
            repo: self.repo.clone(),
            machine: self.machine.clone().unwrap_or_default(),
            size: self.size.map(|size| size.as_spec()).unwrap_or_default(),
            state: self.state.label().to_string(),
            per_hour,
            today,
        }
    }

    /// What the QUEUE tab says of it: where merges are tested and land,
    /// or why they wait and how to land them here instead.
    pub(super) fn line(&self) -> String {
        let machine = self.machine.as_deref().unwrap_or_default();
        let here = "Stop it on the HOST tab (/cloud stop-runner) to land them on this computer.";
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
    /// What its member row in MEMBERS says: where merges land, or in red
    /// why they wait.
    pub(super) fn says(&self) -> RunnerSays {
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
mod tests {
    use super::*;

    #[test]
    fn a_poll_means_one_of_the_rows_states() {
        let cases = [
            (None, false, false, RunnerState::Starting),
            (Some(LinkState::Runner), true, false, RunnerState::Landing),
            (Some(LinkState::Runner), false, false, RunnerState::Idle),
            (
                Some(LinkState::Runner),
                false,
                true,
                RunnerState::Hibernated,
            ),
            (
                Some(LinkState::Unreachable { misses: 1 }),
                true,
                false,
                RunnerState::Unreachable,
            ),
            (
                Some(LinkState::Fallback),
                false,
                false,
                RunnerState::Fallback,
            ),
            (Some(LinkState::Stopped), false, false, RunnerState::Stopped),
        ];
        for (link, busy, asleep, state) in cases {
            assert_eq!(
                state_of(link, busy, asleep),
                state,
                "{link:?} {busy} {asleep}"
            );
        }
    }

    #[test]
    fn the_row_shows_the_machine_its_state_and_its_costs() {
        let mut shown = Shown::new("aura-harness".to_string());
        let starting = shown.row();
        assert_eq!(starting.state, "starting");
        assert!(starting.per_hour.is_empty() && starting.machine.is_empty());

        shown.started(
            "aura-queue-1a2b3c4d".to_string(),
            MachineSize::S16x64,
            &PriceRates::boxd_list(),
        );
        shown.observe(RunnerState::Landing);
        let landing = shown.row();
        assert_eq!(landing.machine, "aura-queue-1a2b3c4d");
        assert_eq!(landing.size, "16x64");
        assert_eq!(landing.state, "landing");
        assert!(landing.per_hour.starts_with('€') && landing.per_hour.ends_with("/h"));
        assert!(landing.today.ends_with(" today"));

        shown.stopped(None);
        assert!(shown.is_stopped());
        shown.observe(RunnerState::Landing);
        assert_eq!(shown.row().state, "stopped: the hub lands", "a stop sticks");
    }

    #[test]
    fn a_failed_start_shows_until_the_runner_is_up() {
        let mut shown = Shown::new("aura-harness".to_string());
        shown.start_failed();
        assert_eq!(shown.row().state, "can't start: merges wait");
        shown.observe(state_of(None, true, false));
        assert_eq!(
            shown.row().state,
            "can't start: merges wait",
            "still not up"
        );
        assert!(
            shown.line().contains("/cloud stop-runner"),
            "{}",
            shown.line()
        );

        shown.started(
            "aura-queue-1a2b3c4d".to_string(),
            MachineSize::S8x32,
            &PriceRates::boxd_list(),
        );
        shown.observe(state_of(Some(LinkState::Runner), true, false));
        assert_eq!(shown.row().state, "landing");
        assert_eq!(
            shown.line(),
            "Merges are tested and land on the cloud runner aura-queue-1a2b3c4d."
        );
    }

    #[test]
    fn the_queue_tab_says_why_merges_wait_and_where_they_land() {
        let mut shown = Shown::new("aura-harness".to_string());
        assert!(shown.line().contains("starting; they wait for it"));
        shown.started(
            "aura-queue-1a2b3c4d".to_string(),
            MachineSize::S8x32,
            &PriceRates::boxd_list(),
        );
        shown.observe(RunnerState::Unreachable);
        assert_eq!(shown.row().state, "unreachable: merges wait");
        assert!(shown.line().starts_with(
            "The cloud runner aura-queue-1a2b3c4d can't be reached; merges wait for it."
        ));
        shown.stopped(None);
        assert_eq!(
            shown.line(),
            "The cloud runner is stopped; merges land on this computer."
        );
    }

    #[test]
    fn a_runner_the_app_stopped_says_why_and_starts_again() {
        let mut shown = Shown::new("aura-harness".to_string());
        shown.stopped(Some("it landed nothing"));
        assert!(shown.is_stopped() && shown.stopped_by_app());
        assert!(
            shown.line().contains("(it landed nothing)"),
            "{}",
            shown.line()
        );
        assert!(shown.line().contains("tried again later"));
        shown.resumed();
        assert!(!shown.is_stopped() && !shown.stopped_by_app());
        assert_eq!(shown.row().state, "starting");
        shown.stopped(None);
        assert!(!shown.stopped_by_app(), "the user's stop is for good");
    }

    #[test]
    fn its_member_row_says_where_merges_land_or_in_red_why_they_wait() {
        let mut shown = Shown::new("aura-harness".to_string());
        assert!(shown.says().busy, "starting");
        shown.machine = Some("aura-queue-1".to_string());
        shown.observe(RunnerState::Landing);
        assert_eq!(shown.says().title, "Landing on aura-queue-1");
        assert!(shown.says().busy);
        shown.observe(RunnerState::Idle);
        assert!(
            !shown.says().busy,
            "idle is not busy, though its line is the same"
        );
        shown.observe(RunnerState::Unreachable);
        assert_eq!(
            shown.says().error.as_deref(),
            Some("aura-queue-1 can't be reached; merges wait")
        );
        shown.stopped(Some("it landed nothing"));
        assert!(shown.says().title.contains("(it landed nothing)"));
        assert_eq!(shown.says().error, None);
    }

    #[test]
    fn a_runner_in_trouble_says_what_the_app_does_until_it_lands_again() {
        let mut shown = Shown::new("aura-harness".to_string());
        shown.machine = Some("aura-queue-1".to_string());
        shown.observe(RunnerState::Landing);
        let note =
            "The cloud runner aura-queue-1: its lease ran out. Starting it afresh".to_string();
        shown.troubled(Some(note.clone()));
        assert_eq!(shown.line(), note);
        assert_eq!(shown.says().error.as_deref(), Some(note.as_str()));
        shown.troubled(None);
        assert_eq!(
            shown.line(),
            "Merges are tested and land on the cloud runner aura-queue-1."
        );
        shown.troubled(Some(note));
        shown.stopped(Some("it landed nothing"));
        assert!(
            shown.line().contains("(it landed nothing)"),
            "a hand-back says why"
        );
    }
}
