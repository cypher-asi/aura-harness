//! The app's beat for its supervisor (`app.json` in the supervisor's run
//! folder, [`crate::app_log::supervision`]): written on each watchdog
//! tick, and at once when the app starts, quits or froze, so the
//! supervisor sees a hung app that is still alive.
//!
//! Without a supervisor that names a run folder nothing is written.

use crate::app_log::supervision::{self, AppBeat, Phase};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

struct Beater {
    path: PathBuf,
    pid: u32,
    start_ticks: Option<u64>,
    seq: u64,
    phase: Phase,
    since: Instant,
    /// The last stuck time the watchdog saw, written again with a phase
    stuck: Duration,
}

impl Beater {
    fn write(&mut self) {
        self.seq += 1;
        let beat = AppBeat {
            pid: self.pid,
            start_ticks: self.start_ticks,
            seq: self.seq,
            stuck_ms: supervision::ms(self.stuck),
            phase: self.phase,
            phase_ms: supervision::ms(self.since.elapsed()),
        };
        // A beat that can't be written ages on the supervisor's clock,
        // which is the point: it ends an app that stops writing.
        let _ = supervision::write_json(&self.path, &beat);
    }

    fn enter(&mut self, phase: Phase) {
        if self.phase != phase {
            self.phase = phase;
            self.since = Instant::now();
        }
    }
}

fn beater() -> Option<&'static Mutex<Beater>> {
    static BEATER: OnceLock<Option<Mutex<Beater>>> = OnceLock::new();
    BEATER
        .get_or_init(|| {
            let (dir, _) = supervision::from_env(|name| std::env::var(name).ok())?;
            Some(Mutex::new(Beater {
                path: supervision::beat_path(&dir),
                pid: std::process::id(),
                start_ticks: supervision::start_ticks(None),
                seq: 0,
                phase: Phase::Starting,
                since: Instant::now(),
                stuck: Duration::ZERO,
            }))
        })
        .as_ref()
}

fn with_beater(change: impl FnOnce(&mut Beater)) {
    if let Some(beater) = beater() {
        let mut beater = beater.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut beater);
        beater.write();
    }
}

/// Write a beat in `phase` now.
pub(super) fn enter(phase: Phase) {
    with_beater(|beater| beater.enter(phase));
}

/// The watchdog's tick: it sees the app stuck for `stuck`.
pub(super) fn tick(stuck: Duration) {
    with_beater(|beater| beater.stuck = stuck);
}

/// The watchdog started: a starting app now runs. A quit or a freeze
/// already under way stays what it is.
pub(super) fn running() {
    with_beater(|beater| {
        if beater.phase == Phase::Starting {
            beater.enter(Phase::Running);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_beat_goes_up_by_one_and_says_its_phase_and_stuck_time() {
        let dir = tempfile::tempdir().unwrap();
        let path = supervision::beat_path(dir.path());
        let mut beater = Beater {
            path: path.clone(),
            pid: 42,
            start_ticks: Some(9),
            seq: 0,
            phase: Phase::Starting,
            since: Instant::now(),
            stuck: Duration::ZERO,
        };
        beater.write();
        beater.stuck = Duration::from_secs(61);
        beater.enter(Phase::Quitting);
        beater.write();
        let beat: AppBeat = supervision::read_json(&path).unwrap();
        assert_eq!(beat.seq, 2);
        assert_eq!(beat.pid, 42);
        assert_eq!(beat.start_ticks, Some(9));
        assert_eq!(beat.phase, Phase::Quitting);
        assert_eq!(beat.stuck_ms, 61_000);
        assert!(beat.phase_ms < 60_000, "the phase's clock began anew");
    }
}
