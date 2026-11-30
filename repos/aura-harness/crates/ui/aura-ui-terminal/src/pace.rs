//! How fast the loading animation goes: twice a tick while the app has
//! time to spare, slower as its own work fills the time, whether that
//! work is the app's or the machine is too busy to give it time.

use std::time::{Duration, Instant};

/// How often the loading animation steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnimationPace {
    /// Twice a tick: both with the tick, or the second between ticks
    /// where the desktop retouches the quads already drawn
    Twice,
    /// Once a tick
    #[default]
    Once,
    /// Every other tick while only the loading animation moves
    EveryOther,
}

/// How long busy time is measured over before the pace may change.
const WINDOW: Duration = Duration::from_millis(500);

/// The share of time the UI thread spends working, measured over
/// [`WINDOW`]s and smoothed, and the pace it calls for. The pace slows
/// past one share and comes back only under a lower one, so it does not
/// flap between two.
#[derive(Debug, Clone)]
pub struct Load {
    since: Instant,
    busy: Duration,
    share: f32,
    pace: AnimationPace,
    /// The pace stays as it is however busy the thread gets
    fixed: bool,
}

impl Load {
    /// Nothing measured yet: the animation at full pace.
    #[must_use]
    pub const fn new(now: Instant) -> Self {
        Self {
            since: now,
            busy: Duration::ZERO,
            share: 0.0,
            pace: AnimationPace::Twice,
            fixed: false,
        }
    }

    /// A meter that keeps to `pace` whatever it is told.
    #[must_use]
    pub fn fixed(pace: AnimationPace) -> Self {
        Self {
            pace,
            fixed: true,
            ..Self::new(Instant::now())
        }
    }

    /// The UI thread spent `busy` working.
    pub fn add(&mut self, busy: Duration) {
        self.busy += busy;
    }

    /// The pace for the work done lately, as of `now`.
    pub fn pace(&mut self, now: Instant) -> AnimationPace {
        let over = now.saturating_duration_since(self.since);
        if over >= WINDOW && !self.fixed {
            let share = (self.busy.as_secs_f32() / over.as_secs_f32()).min(1.0);
            self.share = f32::midpoint(self.share, share);
            self.pace = next_pace(self.pace, self.share);
            self.since = now;
            self.busy = Duration::ZERO;
        }
        self.pace
    }
}

/// The pace after `pace` once the UI thread was busy `share` of the time.
fn next_pace(pace: AnimationPace, share: f32) -> AnimationPace {
    match pace {
        AnimationPace::Twice if share > 0.3 => AnimationPace::Once,
        AnimationPace::Once if share > 0.55 => AnimationPace::EveryOther,
        AnimationPace::Once if share < 0.15 => AnimationPace::Twice,
        AnimationPace::EveryOther if share < 0.35 => AnimationPace::Once,
        pace => pace,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pace after `windows` windows each `busy` of its 500 ms busy.
    fn after(load: &mut Load, now: &mut Instant, busy: u64, windows: usize) -> AnimationPace {
        let mut pace = load.pace(*now);
        for _ in 0..windows {
            load.add(Duration::from_millis(busy));
            *now += WINDOW;
            pace = load.pace(*now);
        }
        pace
    }

    #[test]
    fn the_pace_slows_as_work_fills_the_time_and_comes_back_once_it_eases() {
        let mut now = Instant::now();
        let mut load = Load::new(now);
        assert_eq!(load.pace(now), AnimationPace::Twice, "nothing done yet");
        assert_eq!(after(&mut load, &mut now, 50, 4), AnimationPace::Twice);

        // Busy most of the time, a step down a window.
        assert_eq!(after(&mut load, &mut now, 400, 1), AnimationPace::Once);
        assert_eq!(
            after(&mut load, &mut now, 400, 1),
            AnimationPace::EveryOther
        );

        // Between the two shares it stays where it is.
        assert_eq!(
            after(&mut load, &mut now, 220, 4),
            AnimationPace::EveryOther
        );
        assert_eq!(after(&mut load, &mut now, 100, 2), AnimationPace::Once);
        assert_eq!(after(&mut load, &mut now, 0, 3), AnimationPace::Twice);
    }

    #[test]
    fn a_fixed_meter_keeps_its_pace() {
        let mut now = Instant::now();
        let mut load = Load::fixed(AnimationPace::EveryOther);
        assert_eq!(after(&mut load, &mut now, 0, 3), AnimationPace::EveryOther);
    }

    #[test]
    fn work_inside_a_window_waits_for_it_to_end() {
        let mut now = Instant::now();
        let mut load = Load::new(now);
        load.add(WINDOW);
        now += WINDOW / 2;
        assert_eq!(load.pace(now), AnimationPace::Twice);
        now += WINDOW / 2;
        assert_eq!(load.pace(now), AnimationPace::Once);
    }
}
