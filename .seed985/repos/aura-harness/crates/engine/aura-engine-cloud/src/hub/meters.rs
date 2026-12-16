//! Each machine's running cost, kept by its [`CostMeter`] and recorded
//! on its ledger as an `accrued` row, so a hub started later counts on
//! from it rather than from nothing.
//!
//! - Seeding reads a placed agent's ledger once, off the async threads,
//!   for its latest `accrued` row and boxd's latest reading.
//! - Recording writes a row for each meter whose total grew: on the usage
//!   tick, when its machine is put to sleep, and when the hub shuts down.
//!   A crash loses at most a usage tick's estimate.

use std::sync::Arc;

use crate::provider::UsageReading;

use super::CloudHub;

/// Ledger rows read for a meter's seed: enough to reach past a day of
/// usage rows written since the last `accrued` one.
const SEED_ROWS: usize = 500;

impl CloudHub {
    /// Seed the meters of the placed agents not seeded yet from their
    /// machines' ledgers.
    pub(super) async fn seed_meters(self: &Arc<Self>) {
        let unseeded: Vec<(String, String)> = self
            .placed()
            .into_iter()
            .filter(|(hex, _)| !self.meter_seeded(hex))
            .filter_map(|(hex, _)| Some((self.fleet.view(&hex)?.ledger, hex)))
            .map(|(ledger, hex)| (hex, ledger))
            .collect();
        if unseeded.is_empty() {
            return;
        }
        let ledger = Arc::clone(&self.ledger);
        let read = tokio::task::spawn_blocking(move || {
            (unseeded.into_iter())
                .map(|(hex, zns)| (hex, ledger.rows(&zns, SEED_ROWS)))
                .collect::<Vec<_>>()
        });
        let Ok(read) = read.await else {
            tracing::warn!("Reading the machines' ledgers for their costs failed");
            return;
        };
        let mut tracks = self.tracks.lock();
        for (hex, rows) in read {
            let track = tracks.entry(hex).or_default();
            if !track.meter.is_seeded() {
                track.meter.resume(&self.costs, &rows, &track.samples);
            }
        }
    }

    /// [`Self::record_accrued_now`], off the async threads.
    pub(super) async fn record_accrued(self: &Arc<Self>) {
        let hub = Arc::clone(self);
        if tokio::task::spawn_blocking(move || hub.record_accrued_now())
            .await
            .is_err()
        {
            tracing::warn!("Recording the machines' costs failed");
        }
    }

    /// Record each machine's total that grew since it was last recorded,
    /// after taking in boxd's latest reading.
    pub(super) fn record_accrued_now(&self) {
        let readings: Vec<(String, Option<UsageReading>)> = (self.tracks.lock().keys())
            .map(|hex| (hex.clone(), self.fleet.view(hex).and_then(|v| v.usage)))
            .collect();
        let due: Vec<(String, UsageReading)> = {
            let mut tracks = self.tracks.lock();
            (readings.into_iter())
                .filter_map(|(hex, reading)| {
                    let track = tracks.get_mut(&hex)?;
                    if let Some(reading) = &reading {
                        track.meter.settle(&self.costs, reading, &track.samples);
                    }
                    Some((hex, track.meter.take_unrecorded(&self.costs)?))
                })
                .collect()
        };
        for (hex, total) in due {
            self.fleet.record_accrued(&hex, total);
        }
    }

    /// `hex`'s machine went to sleep: price nothing until it wakes, and
    /// record what it cost so far.
    pub(super) fn pause_meter(&self, hex: &str) {
        let total = {
            let mut tracks = self.tracks.lock();
            let Some(track) = tracks.get_mut(hex) else {
                return;
            };
            track.meter.pause();
            track.meter.take_unrecorded(&self.costs)
        };
        if let Some(total) = total {
            self.fleet.record_accrued(hex, total);
        }
    }

    fn meter_seeded(&self, hex: &str) -> bool {
        (self.tracks.lock().get(hex)).is_some_and(|track| track.meter.is_seeded())
    }

    /// `agent`'s meter as it stands, for tests.
    #[cfg(test)]
    pub(super) fn meter_of(&self, hex: &str) -> crate::cost::CostMeter {
        (self.tracks.lock().get(hex))
            .map(|track| track.meter.clone())
            .unwrap_or_default()
    }
}
