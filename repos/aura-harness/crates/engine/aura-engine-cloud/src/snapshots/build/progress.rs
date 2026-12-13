//! A project build's progress in aura.log while cargo runs: its Cargo
//! workspace, the crates compiled (of about how many), how long it has
//! run and how long since cargo last printed anything.
//!
//! The boot screen gets every `Compiling` line as a waiting line; the log
//! gets a line at most every [`MIN_GAP`] while cargo compiles, one at
//! each workspace's `Finished`, and one every [`HEARTBEAT`] while cargo
//! is silent (a long link, a build script), so a slow build reads apart
//! from a hung one.

use std::future::Future;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use super::bar::CargoBar;
use crate::snapshots::build_watch::{BuildWatch, LineKind};

/// Longest the log goes without a progress line while a build runs.
pub(in crate::snapshots) const HEARTBEAT: Duration = Duration::from_secs(60);
/// Shortest time between two progress lines while cargo compiles.
pub(in crate::snapshots) const MIN_GAP: Duration = Duration::from_secs(30);
/// How often a silent build is checked on.
const TICK: Duration = Duration::from_secs(15);

/// When a build's progress line is due. Pure: every call is given the
/// time.
#[derive(Debug, Clone, Copy)]
pub(in crate::snapshots) struct Progress {
    started: Instant,
    last_line: Instant,
    logged: Instant,
}

impl Progress {
    /// A build that began at `now`.
    pub(in crate::snapshots) fn new(now: Instant) -> Self {
        Self {
            started: now,
            last_line: now,
            logged: now,
        }
    }

    /// A line of `kind` printed at `now`: whether a progress line is due,
    /// counted as logged when it is.
    pub(in crate::snapshots) fn line(&mut self, kind: LineKind, now: Instant) -> bool {
        self.last_line = now;
        let due = match kind {
            LineKind::Finished => true,
            LineKind::Compiling => now.saturating_duration_since(self.logged) >= MIN_GAP,
            LineKind::Other => false,
        };
        if due {
            self.logged = now;
        }
        due
    }

    /// Whether a progress line is due at `now` with no new line,
    /// counted as logged when it is.
    pub(in crate::snapshots) fn tick(&mut self, now: Instant) -> bool {
        let due = now.saturating_duration_since(self.logged) >= HEARTBEAT;
        if due {
            self.logged = now;
        }
        due
    }

    /// How long the build has run at `now`.
    pub(in crate::snapshots) fn elapsed(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.started)
    }

    /// How long cargo has printed nothing, at `now`.
    pub(in crate::snapshots) fn quiet(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.last_line)
    }
}

/// A build's [`BuildWatch`] and [`Progress`], on `builder`.
pub(in crate::snapshots) struct Watching<'a> {
    watch: BuildWatch,
    progress: Progress,
    builder: &'a str,
    /// What cargo's progress bar last showed in this workspace.
    bar: Option<CargoBar>,
}

impl<'a> Watching<'a> {
    /// `watch` of a build on `builder` that began at `now`.
    pub(in crate::snapshots) fn new(watch: BuildWatch, builder: &'a str, now: Instant) -> Self {
        Self {
            watch,
            progress: Progress::new(now),
            builder,
            bar: None,
        }
    }

    /// Take `line`, printed at `now`, logging progress when due. Returns
    /// the boot's new waiting line, as [`BuildWatch::see`].
    pub(in crate::snapshots) fn see(&mut self, line: &str, now: Instant) -> Option<String> {
        let shown = self.watch.see(line, self.builder);
        let kind = LineKind::of(line);
        if kind == LineKind::Finished {
            self.bar = None;
        }
        if self.progress.line(kind, now) {
            self.log(now);
        }
        shown
    }

    /// Take what cargo draws over its unfinished line: its progress bar,
    /// whose units building are logged with the next progress line.
    pub(in crate::snapshots) fn drawn(&mut self, drawn: &str) {
        if let Some(bar) = CargoBar::parse(drawn) {
            self.bar = Some(bar);
        }
    }

    /// Log progress at `now` when cargo has been silent long enough.
    fn tick(&mut self, now: Instant) {
        if self.progress.tick(now) {
            self.log(now);
        }
    }

    fn log(&self, now: Instant) {
        let (units, running) = self
            .bar
            .as_ref()
            .map_or(("", ""), |bar| (bar.units.as_str(), bar.running.as_str()));
        tracing::info!(
            builder = self.builder,
            workspace = self.watch.part(),
            crates = self.watch.compiled(),
            expected = self.watch.expected(),
            elapsed_s = self.progress.elapsed(now).as_secs(),
            quiet_s = self.progress.quiet(now).as_secs(),
            units,
            running,
            "snapshot build progress"
        );
    }

    /// The crates compiled.
    pub(in crate::snapshots) fn compiled(&self) -> u64 {
        self.watch.compiled()
    }
}

/// `work`, checking on `watching` every [`TICK`] while it runs so a
/// silent build still logs its progress.
pub(in crate::snapshots) async fn with_heartbeat<F: Future>(
    work: F,
    watching: Option<&Mutex<Watching<'_>>>,
) -> F::Output {
    let Some(watching) = watching else {
        return work.await;
    };
    let mut ticks = tokio::time::interval(TICK);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    tokio::pin!(work);
    loop {
        tokio::select! {
            biased;
            out = &mut work => return out,
            _ = ticks.tick() => watching.lock().tick(Instant::now()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, secs: u64) -> Instant {
        start + Duration::from_secs(secs)
    }

    #[test]
    fn the_bar_cargo_drew_last_is_kept_until_its_workspace_finishes() {
        let start = Instant::now();
        let watch = BuildWatch::new(std::path::Path::new(""), "cargo test --no-run", false);
        let mut watching = Watching::new(watch, "b1", start);
        watching.drawn("    Building [=>  ] 9/12: librocksdb-sys(build)");
        watching.drawn("   Compiling rocksdb v0.24.0");
        let running =
            |watching: &Watching<'_>| watching.bar.as_ref().map(|bar| bar.running.clone());
        assert_eq!(running(&watching).as_deref(), Some("librocksdb-sys(build)"));
        watching.see("   Compiling rocksdb v0.24.0", at(start, 5));
        assert_eq!(running(&watching).as_deref(), Some("librocksdb-sys(build)"));
        watching.see("    Finished `test` profile", at(start, 9));
        assert_eq!(running(&watching), None, "the next workspace starts afresh");
    }

    #[test]
    fn a_silent_build_is_due_after_a_heartbeat() {
        let start = Instant::now();
        let mut progress = Progress::new(start);
        assert!(!progress.tick(at(start, 59)));
        assert!(progress.tick(at(start, 60)));
        assert!(!progress.tick(at(start, 61)), "just logged");
        assert!(progress.tick(at(start, 120)));
        assert_eq!(progress.elapsed(at(start, 120)), Duration::from_secs(120));
        assert_eq!(progress.quiet(at(start, 120)), Duration::from_secs(120));
    }

    #[test]
    fn compiling_lines_are_logged_at_most_every_min_gap() {
        let start = Instant::now();
        let mut progress = Progress::new(start);
        assert!(!progress.line(LineKind::Compiling, at(start, 10)));
        assert!(!progress.line(LineKind::Compiling, at(start, 29)));
        assert!(progress.line(LineKind::Compiling, at(start, 30)));
        assert!(!progress.line(LineKind::Compiling, at(start, 45)));
        assert!(progress.line(LineKind::Compiling, at(start, 60)));
    }

    #[test]
    fn a_finished_workspace_is_always_logged() {
        let start = Instant::now();
        let mut progress = Progress::new(start);
        assert!(progress.line(LineKind::Finished, at(start, 1)));
        assert!(progress.line(LineKind::Finished, at(start, 2)));
    }

    #[test]
    fn any_line_resets_the_quiet_clock_but_logs_nothing() {
        let start = Instant::now();
        let mut progress = Progress::new(start);
        assert!(!progress.line(LineKind::Other, at(start, 50)));
        assert_eq!(progress.quiet(at(start, 70)), Duration::from_secs(20));
        assert!(
            progress.tick(at(start, 70)),
            "the heartbeat counts from the last log"
        );
    }

    #[test]
    fn a_line_kind_is_read_from_its_first_word() {
        assert_eq!(LineKind::of("   Compiling serde v1.0"), LineKind::Compiling);
        assert_eq!(
            LineKind::of("    Finished `test` profile"),
            LineKind::Finished
        );
        assert_eq!(LineKind::of("warning: unused"), LineKind::Other);
    }
}
