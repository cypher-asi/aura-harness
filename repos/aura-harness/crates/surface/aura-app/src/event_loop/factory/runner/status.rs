//! What the HOST tab shows of a repo's runner: its machine, size, state
//! and costs, kept as its polls find them.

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
        }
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
    }

    /// A poll found it in `state`: the time since the last one is billed
    /// at the state it was in then.
    pub(super) fn observe(&mut self, state: RunnerState) {
        if self.state == RunnerState::Stopped {
            return;
        }
        self.bill();
        self.state = state;
    }

    /// The user stopped it.
    pub(super) fn stopped(&mut self) {
        self.bill();
        self.state = RunnerState::Stopped;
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
}

/// The state a poll's `link` answer means: `None` before the runner was
/// up; `busy` when entries wait or run; `asleep` when its machine is.
pub(super) fn state_of(link: Option<LinkState>, busy: bool, asleep: bool) -> RunnerState {
    match link {
        None => RunnerState::Starting,
        Some(LinkState::Stopped) => RunnerState::Stopped,
        Some(LinkState::Fallback | LinkState::Unreachable { .. }) => RunnerState::Fallback,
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
                RunnerState::Fallback,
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

        shown.stopped();
        assert!(shown.is_stopped());
        shown.observe(RunnerState::Landing);
        assert_eq!(shown.row().state, "stopped: the hub lands", "a stop sticks");
    }
}
