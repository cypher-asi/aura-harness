//! The heartbeat task: a [`Pulse`] every [`PULSE_EVERY`] for each entry
//! of the run under way, with its check's when one runs.

use super::sample::Sampler;
use super::{Pulse, PULSE_EVERY};
use crate::live::Feed;
use tokio_util::sync::CancellationToken;

/// Beat into `feed` until `stop`, or until no run is under way.
pub(in crate::live) async fn beat(feed: Feed, stop: CancellationToken) {
    let first = tokio::time::Instant::now() + PULSE_EVERY;
    let mut ticks = tokio::time::interval_at(first, PULSE_EVERY);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let every_secs = u32::try_from(PULSE_EVERY.as_secs()).unwrap_or(u32::MAX);
    let mut sampler = Sampler::default();
    loop {
        tokio::select! {
            () = stop.cancelled() => return,
            _ = ticks.tick() => {}
        }
        let check = match feed.watched() {
            Some(watch) => Some(sampler.sample(&watch.watched()).await),
            None => None,
        };
        // A run that ended while its check was read gets no pulse, nor
        // does the next run, whose own heartbeat follows it.
        let waiting = feed.waiting();
        let pulse = Pulse {
            every_secs,
            check,
            waiting,
        };
        if stop.is_cancelled() || !feed.pulse(&pulse) {
            return;
        }
    }
}
