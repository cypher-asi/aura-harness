//! What a machine costs: boxd's meter reading, plus a live estimate for
//! the time since that reading.
//!
//! boxd meters every second but settles every 15 minutes and lags up to
//! about 25 minutes, so its figure trails. [`CostModel::estimate`] prices
//! the host samples taken after the reading's end with the same rules
//! boxd bills by: active vCPU only, memory in use, disk written.
//!
//! [`CostMeter`] keeps a machine's running total as samples come, for
//! as long as the machine lives: what was recorded on its ledger (an
//! `accrued` row) or boxd's reading, plus what was priced since.
//!
//! ## Determinism
//!
//! The total is a pure function of the latest `usage` ledger row and the
//! samples: replaying the same inputs gives the same figure.

use aura_config::CloudConfig;
use aura_core_types::{PriceRates, VmEvent, VmPayload, VmUsage};
use serde::{Deserialize, Serialize};

use crate::provider::UsageReading;

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const MS_PER_HOUR: f64 = 3_600_000.0;

mod meter;
pub use meter::{CostMeter, MAX_GAP_MS};

/// One host sample, as far as cost is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CostSample {
    /// When it was taken, Unix milliseconds.
    pub at_ms: u64,
    /// CPU-seconds busy since boot, summed over CPUs.
    pub cpu_busy_secs: f64,
    /// Memory in use, bytes.
    pub mem_used_bytes: u64,
    /// Disk written, bytes.
    pub disk_used_bytes: u64,
}

/// A machine's cost as shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostEstimate {
    /// boxd's figure, through `metered_until_ms`.
    pub metered: f64,
    /// End of boxd's figure, Unix milliseconds (0 = none yet).
    pub metered_until_ms: u64,
    /// Whether boxd's figure is final.
    pub complete: bool,
    /// Estimated cost since `metered_until_ms`.
    pub estimated: f64,
    /// Estimated rate right now, per hour.
    pub per_hour: f64,
    /// Currency of every figure.
    pub currency: String,
}

impl CostEstimate {
    /// Metered plus estimated.
    #[must_use]
    pub fn total(&self) -> f64 {
        self.metered + self.estimated
    }
}

/// Prices usage.
#[derive(Debug, Clone, PartialEq)]
pub struct CostModel {
    rates: PriceRates,
}

impl CostModel {
    /// A model at `rates`.
    #[must_use]
    pub const fn new(rates: PriceRates) -> Self {
        Self { rates }
    }

    /// boxd's list prices with `config`'s overrides.
    #[must_use]
    pub fn from_config(config: &CloudConfig) -> Self {
        let mut rates = PriceRates::boxd_list();
        if let Some(rate) = config.price_vcpu_hour {
            rates.vcpu_hour = rate;
        }
        if let Some(rate) = config.price_mem_gib_hour {
            rates.mem_gib_hour = rate;
        }
        if let Some(rate) = config.price_disk_gib_hour {
            rates.disk_gib_hour = rate;
        }
        Self { rates }
    }

    /// The rates in force.
    #[must_use]
    pub const fn rates(&self) -> &PriceRates {
        &self.rates
    }

    /// The cost of the stretch between two samples.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn between(&self, from: &CostSample, to: &CostSample) -> f64 {
        if to.at_ms <= from.at_ms {
            return 0.0;
        }
        let hours = (to.at_ms - from.at_ms) as f64 / MS_PER_HOUR;
        // A reboot resets the counter; count nothing for that stretch.
        let vcpu_hours = (to.cpu_busy_secs - from.cpu_busy_secs).max(0.0) / 3600.0;
        let mem_gib = (from.mem_used_bytes as f64 + to.mem_used_bytes as f64) / 2.0 / GIB;
        let disk_gib = (from.disk_used_bytes as f64 + to.disk_used_bytes as f64) / 2.0 / GIB;
        self.rates
            .price(vcpu_hours, mem_gib * hours, disk_gib * hours)
    }

    /// boxd's reading plus an estimate over `samples` taken after it.
    /// Samples must be in time order.
    #[must_use]
    pub fn estimate(&self, metered: Option<&UsageReading>, samples: &[CostSample]) -> CostEstimate {
        let (metered_cost, until_ms, complete, currency) = metered.map_or_else(
            || (0.0, 0, false, self.rates.currency.clone()),
            |reading| {
                (
                    reading.usage.cost(),
                    reading.usage.until_ms,
                    reading.usage.complete,
                    reading.currency.clone(),
                )
            },
        );
        let after: Vec<&CostSample> = samples.iter().filter(|s| s.at_ms >= until_ms).collect();
        let estimated = if complete {
            0.0
        } else {
            after
                .windows(2)
                .map(|pair| self.between(pair[0], pair[1]))
                .sum()
        };
        #[allow(clippy::cast_precision_loss)]
        let per_hour = match samples {
            [.., prev, last] if last.at_ms > prev.at_ms => {
                self.between(prev, last) * MS_PER_HOUR / (last.at_ms - prev.at_ms) as f64
            }
            _ => 0.0,
        };
        CostEstimate {
            metered: metered_cost,
            metered_until_ms: until_ms,
            complete,
            estimated,
            per_hour,
            currency,
        }
    }
}

/// The latest meter reading among ledger rows: the `usage` or
/// `destroyed` row with the latest `until_ms` (a complete one wins).
#[must_use]
pub fn latest_reading(rows: &[VmPayload]) -> Option<UsageReading> {
    rows.iter()
        .filter(|row| matches!(row.event, VmEvent::Usage | VmEvent::Destroyed))
        .filter_map(|row| row.usage.map(|usage| (usage, row.currency.clone())))
        .max_by_key(|(usage, _)| (usage.complete, usage.until_ms))
        .map(
            |(usage, currency): (VmUsage, Option<String>)| UsageReading {
                usage,
                currency: currency.unwrap_or_else(|| "eur".to_string()),
            },
        )
}

#[cfg(test)]
mod tests;
