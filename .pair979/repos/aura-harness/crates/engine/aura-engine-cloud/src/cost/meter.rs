//! A machine's running cost, kept as its host samples come.
//!
//! The meter holds a base (what the machine's ledger recorded it had
//! cost, an `accrued` row, or boxd's reading when that covers more) and
//! the cost priced pair by pair since the base, so a sample costs O(1)
//! and the total does not stop at the hour of samples the hub keeps.
//!
//! ## Invariants
//!
//! - Only pairs of samples that both come after the base are priced, so
//!   nothing is counted twice across a re-base.
//! - A stretch longer than [`MAX_GAP_MS`] between samples is not priced:
//!   the machine was asleep or its socket was down.
//! - Re-basing prices the samples since the new base afresh: the live
//!   part equals what [`CostModel::between`] sums over the same pairs.

use aura_core_types::{VmEvent, VmPayload, VmUsage};

use super::{latest_reading, CostEstimate, CostModel, CostSample, MS_PER_HOUR};
use crate::provider::UsageReading;

/// Longest stretch between two samples that is still priced.
pub const MAX_GAP_MS: u64 = 60_000;

/// What a machine has cost so far, kept up as samples come.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CostMeter {
    /// Cost through `base_ms`: recorded, or boxd's reading.
    base: f64,
    /// End of what `base` covers, Unix milliseconds (0 = from the start).
    base_ms: u64,
    /// Cost priced from the samples since `base_ms`.
    live: f64,
    /// The latest sample.
    last: Option<CostSample>,
    /// Rate of the latest priced pair, per hour.
    per_hour: f64,
    /// boxd's reading applied, when one was.
    reading: Option<UsageReading>,
    /// Currency of every figure; the model's until a row or reading says.
    currency: Option<String>,
    /// Whether the ledger was read for an earlier total.
    seeded: bool,
    /// The total last recorded on the ledger, micro-units.
    recorded_micro: i64,
}

impl CostMeter {
    /// Price the stretch from the last sample to `sample`, when it is
    /// after the base and short enough to have run all along.
    pub fn add(&mut self, model: &CostModel, sample: CostSample) {
        let Some(last) = self.last else {
            self.last = Some(sample);
            return;
        };
        if sample.at_ms <= last.at_ms {
            return;
        }
        self.per_hour = 0.0;
        if counts(&last, &sample, self.base_ms) && !self.is_complete() {
            let cost = model.between(&last, &sample);
            self.live += cost;
            self.per_hour = rate(cost, sample.at_ms - last.at_ms);
        }
        self.last = Some(sample);
    }

    /// The machine went to sleep: the next sample starts afresh.
    pub fn pause(&mut self) {
        self.last = None;
        self.per_hour = 0.0;
    }

    /// Take what the machine's ledger `rows` say it cost: its latest
    /// `accrued` row as the base, then boxd's latest reading when that
    /// covers more. The live part is priced again from `samples`.
    pub fn resume(&mut self, model: &CostModel, rows: &[VmPayload], samples: &[CostSample]) {
        // A reading taken before the ledger was read is weighed again.
        let held = self.reading.take();
        let accrued = rows
            .iter()
            .filter(|row| row.event == VmEvent::Accrued)
            .filter_map(|row| row.usage.map(|usage| (usage, row.currency.clone())))
            .max_by_key(|(usage, _)| usage.until_ms);
        if let Some((usage, currency)) = accrued {
            self.recorded_micro = usage.cost_micro;
            self.currency = currency.or_else(|| self.currency.take());
            self.rebase(model, (usage.cost(), usage.until_ms), samples);
        }
        self.seeded = true;
        for reading in [held, latest_reading(rows)].into_iter().flatten() {
            self.settle(model, &reading, samples);
        }
    }

    /// Take boxd's `reading` as the base when it is newer than the one
    /// applied and covers at least what the base does, or is final.
    pub fn settle(&mut self, model: &CostModel, reading: &UsageReading, samples: &[CostSample]) {
        let usage = reading.usage;
        let newer = self.reading.as_ref().is_none_or(|applied| {
            usage.until_ms > applied.usage.until_ms || (usage.complete && !applied.usage.complete)
        });
        if !newer || (usage.until_ms < self.base_ms && !usage.complete) {
            return;
        }
        self.reading = Some(reading.clone());
        self.currency = Some(reading.currency.clone());
        self.rebase(model, (usage.cost(), usage.until_ms), samples);
    }

    /// Whether the ledger was read for an earlier total.
    #[must_use]
    pub const fn is_seeded(&self) -> bool {
        self.seeded
    }

    /// What the machine has cost so far.
    #[must_use]
    pub fn total(&self) -> f64 {
        self.base + self.live
    }

    /// The cost as HOST shows it: boxd's figure, and the rest estimated.
    #[must_use]
    pub fn estimate(&self, model: &CostModel) -> CostEstimate {
        let (metered, metered_until_ms, complete) =
            self.reading.as_ref().map_or((0.0, 0, false), |reading| {
                (
                    reading.usage.cost(),
                    reading.usage.until_ms,
                    reading.usage.complete,
                )
            });
        CostEstimate {
            metered,
            metered_until_ms,
            complete,
            estimated: (self.total() - metered).max(0.0),
            per_hour: self.per_hour,
            currency: self.currency_or(model),
        }
    }

    /// The total to record on the ledger as an `accrued` row, once the
    /// ledger was read and only when it grew since the last one.
    pub fn take_unrecorded(&mut self, model: &CostModel) -> Option<UsageReading> {
        if !self.seeded {
            return None;
        }
        // Costs fit well within i64 micro-units.
        #[allow(clippy::cast_possible_truncation)]
        let micro = (self.total() * 1_000_000.0).round() as i64;
        if micro <= self.recorded_micro {
            return None;
        }
        self.recorded_micro = micro;
        let until_ms = self
            .last
            .map_or(self.base_ms, |last| last.at_ms.max(self.base_ms));
        Some(UsageReading {
            usage: VmUsage {
                cost_micro: micro,
                until_ms,
                complete: self.is_complete(),
                ..VmUsage::default()
            },
            currency: self.currency_or(model),
        })
    }

    /// Set the base to `(cost, until_ms)` and price the samples after it.
    fn rebase(&mut self, model: &CostModel, (cost, until_ms): (f64, u64), samples: &[CostSample]) {
        self.base = cost;
        self.base_ms = until_ms;
        self.live = if self.is_complete() {
            0.0
        } else {
            samples
                .windows(2)
                .filter(|pair| counts(&pair[0], &pair[1], until_ms))
                .map(|pair| model.between(&pair[0], &pair[1]))
                .sum()
        };
    }

    fn is_complete(&self) -> bool {
        self.reading
            .as_ref()
            .is_some_and(|reading| reading.usage.complete)
    }

    fn currency_or(&self, model: &CostModel) -> String {
        self.currency
            .clone()
            .unwrap_or_else(|| model.rates().currency.clone())
    }
}

/// Whether the stretch `from`..`to` is priced over a base through
/// `base_ms`: after it, in order, and short enough.
const fn counts(from: &CostSample, to: &CostSample, base_ms: u64) -> bool {
    from.at_ms >= base_ms && to.at_ms > from.at_ms && to.at_ms - from.at_ms <= MAX_GAP_MS
}

/// `cost` over `ms` milliseconds, per hour.
#[allow(clippy::cast_precision_loss)]
fn rate(cost: f64, ms: u64) -> f64 {
    cost * MS_PER_HOUR / ms as f64
}
