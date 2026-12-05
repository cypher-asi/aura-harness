//! The crashes in the last crash window, and the pause before starting
//! the app again after one.

use super::Limits;
use std::time::{Duration, Instant};

/// The crashes in the last [`Limits::crash_window`].
#[derive(Debug, Default)]
pub(crate) struct Crashes(Vec<Instant>);

impl Crashes {
    /// The pause before starting again after a crash at `now`, or `None`
    /// past [`Limits::max_crashes`] in [`Limits::crash_window`]. It
    /// doubles with each crash in the window, up to
    /// [`Limits::longest_pause`].
    pub(crate) fn pause(&mut self, now: Instant, limits: &Limits) -> Option<Duration> {
        self.0
            .retain(|at| now.saturating_duration_since(*at) < limits.crash_window);
        if self.0.len() >= limits.max_crashes {
            return None;
        }
        let doublings = u32::try_from(self.0.len()).unwrap_or(u32::MAX).min(8);
        self.0.push(now);
        Some(
            limits
                .first_pause
                .saturating_mul(1 << doublings)
                .min(limits.longest_pause),
        )
    }

    pub(crate) fn count(&self) -> usize {
        self.0.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: fn(u64) -> Duration = Duration::from_secs;

    #[test]
    fn restarts_pause_longer_each_time_and_stop_past_the_cap() {
        let limits = Limits::default();
        let start = Instant::now();
        let mut crashes = Crashes::default();
        let pauses: Vec<_> = (0..6)
            .map(|n| crashes.pause(start + S(n), &limits))
            .collect();
        assert_eq!(
            pauses,
            [
                Some(S(2)),
                Some(S(4)),
                Some(S(8)),
                Some(S(16)),
                Some(S(32)),
                None
            ]
        );
        assert_eq!(
            crashes.pause(start + limits.crash_window + S(5), &limits),
            Some(S(2)),
            "the old crashes are past the window"
        );
    }
}
