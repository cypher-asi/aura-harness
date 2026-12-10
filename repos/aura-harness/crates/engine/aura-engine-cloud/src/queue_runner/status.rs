//! What the user sees of a merge queue runner: its state, what it costs
//! now and what it cost today, and stopping it.
//!
//! Today's spend is estimated from the time the runner spent in each
//! state at [`runner_cost`]'s rates; boxd's meter settles later and is
//! the bill.

use std::time::Duration;

use aura_config::MachineSize;
use aura_core_types::PriceRates;
use aura_exec_merge_queue::runner::{RunnerLink, StopError};
use chrono::{DateTime, NaiveDate, Utc};

use super::{runner_cost, RunnerCost};
use crate::error::CloudResult;
use crate::provider::VmProvider;

/// Where a runner is, as its row shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunnerState {
    /// Being made, woken, claimed or cloned
    Starting,
    /// Testing or landing entries
    Landing,
    /// Up with nothing to land
    Idle,
    /// Asleep: hibernated or on standby, disk only
    Hibernated,
    /// Doesn't answer its polls, and merges wait for it
    Unreachable,
    /// Its last start failed, and merges wait for the next try
    StartFailed,
    /// The user asked for the cloud again after landing here: the hub
    /// finishes its run, then hands the lease and its queue back
    HandingBack,
    /// Stopped by the user: the hub lands
    Stopped,
}

impl RunnerState {
    /// The label its row shows.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Landing => "landing",
            Self::Idle => "idle",
            Self::Hibernated => "hibernated",
            Self::Unreachable => "unreachable: merges wait",
            Self::StartFailed => "can't start: merges wait",
            Self::HandingBack => "handing back: the hub finishes its run",
            Self::Stopped => "stopped: the hub lands",
        }
    }

    /// What an hour in this state costs at `cost`'s rates.
    #[must_use]
    pub fn per_hour(self, cost: &RunnerCost) -> f64 {
        match self {
            Self::Landing => cost.busy,
            Self::Starting
            | Self::Idle
            | Self::Unreachable
            | Self::StartFailed
            | Self::HandingBack => cost.idle_awake,
            Self::Hibernated | Self::Stopped => cost.asleep,
        }
    }
}

/// A runner's spend today, estimated from the time it spent in each state.
#[derive(Debug, Clone, PartialEq)]
pub struct SpendMeter {
    cost: RunnerCost,
    day: Option<NaiveDate>,
    today: f64,
}

impl SpendMeter {
    /// A meter for a runner of `size` at `rates`.
    #[must_use]
    pub fn new(size: MachineSize, rates: &PriceRates) -> Self {
        Self {
            cost: runner_cost(size, rates),
            day: None,
            today: 0.0,
        }
    }

    /// The runner spent `elapsed`, up to `now`, in `state`. A new day
    /// (UTC) starts from nothing.
    pub fn record(&mut self, state: RunnerState, elapsed: Duration, now: DateTime<Utc>) {
        let day = now.date_naive();
        if self.day != Some(day) {
            self.day = Some(day);
            self.today = 0.0;
        }
        self.today += state.per_hour(&self.cost) * elapsed.as_secs_f64() / 3600.0;
    }

    /// Spent today so far.
    #[must_use]
    pub const fn today(&self) -> f64 {
        self.today
    }

    /// The rates it prices by.
    #[must_use]
    pub const fn cost(&self) -> &RunnerCost {
        &self.cost
    }
}

/// What [`stop`] did.
#[derive(Debug)]
pub struct Stopped {
    /// Why the runner couldn't be told, if it couldn't (it is stopped
    /// all the same: its lease expires and the hub takes over then)
    pub handback: Option<StopError>,
}

/// Stop `link`'s runner on `machine`: hand the queue and the lease back to
/// the hub ([`RunnerLink::stop`]), then hibernate the machine.
///
/// # Errors
/// boxd refused to hibernate the machine; the hub lands all the same.
pub async fn stop(
    provider: &dyn VmProvider,
    link: &RunnerLink,
    machine: &str,
) -> CloudResult<Stopped> {
    let handback = link.stop().await.err();
    if let Some(error) = &handback {
        tracing::warn!(%error, "The merge queue runner didn't answer its stop");
    }
    provider.hibernate(machine).await?;
    tracing::info!(%machine, "Stopped the merge queue runner; the hub lands");
    Ok(Stopped { handback })
}

#[cfg(test)]
mod tests;
