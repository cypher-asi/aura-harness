//! Quitting quickly and still properly: a clock that says where a quit's
//! time went, independent stops run together under one deadline, and a
//! hard limit on the whole quit.
//!
//! # Invariants
//!
//! - [`stop_together`] never runs past its deadline, however a piece
//!   behaves: a piece still going then is dropped and named, never
//!   waited for.
//! - What must finish (the inbox save, killing background commands) is
//!   awaited by its caller outside [`stop_together`], not handed to it.
//! - [`QuitLimit`] exits the process with status 0 when it fires, which
//!   the desktop's supervisor reads as a quit, not a crash, so an app the
//!   user quit is not started again. Its caller marks the quit first
//!   (`app_log::watchdog::quitting`), which stops freeze restarts and
//!   tells the supervisor the same however the process ends.

use std::future::Future;
use std::pin::Pin;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};
use tracing::{info, warn};

/// Longest a quit may take from the window closing (or the terminal UI
/// ending) to the process exiting. Past it the process exits as is:
/// everything that must be saved was awaited well before this, and what
/// is cut off recovers on the next start.
pub const QUIT_LIMIT: Duration = Duration::from_secs(6);

/// Milliseconds of `took`, for logs.
fn ms(took: Duration) -> u64 {
    u64::try_from(took.as_millis()).unwrap_or(u64::MAX)
}

/// How long each named step of a quit took.
#[derive(Debug)]
pub struct Steps {
    what: &'static str,
    started: Instant,
    last: Instant,
    steps: Vec<(&'static str, Duration)>,
}

impl Steps {
    /// Start timing the quit of `what` ("event loop", "desktop").
    #[must_use]
    pub fn start(what: &'static str) -> Self {
        let now = Instant::now();
        Self {
            what,
            started: now,
            last: now,
            steps: Vec::new(),
        }
    }

    /// `step` ended now: it took the time since the last one ended.
    pub fn mark(&mut self, step: &'static str) {
        let now = Instant::now();
        self.steps.push((step, now - self.last));
        self.last = now;
    }

    /// `step` took `took`, alongside others; it moves no mark.
    pub fn record(&mut self, step: &'static str, took: Duration) {
        self.steps.push((step, took));
    }

    /// The time since the clock started.
    #[must_use]
    pub fn total(&self) -> Duration {
        self.started.elapsed()
    }

    /// The steps so far, in the order they were written.
    #[must_use]
    pub fn steps(&self) -> &[(&'static str, Duration)] {
        &self.steps
    }

    /// Log the steps and the total, and keep them in the swarm journal.
    pub fn report(&self) {
        let total = self.total();
        let line = self
            .steps
            .iter()
            .map(|(name, took)| format!("{name}={}ms", ms(*took)))
            .collect::<Vec<_>>()
            .join(" ");
        info!(what = self.what, total_ms = ms(total), steps = %line, "Shutdown steps");
        let steps: serde_json::Map<String, serde_json::Value> = self
            .steps
            .iter()
            .map(|(name, took)| ((*name).to_string(), ms(*took).into()))
            .collect();
        crate::app_log::swarm::record(
            "shutdown",
            serde_json::json!({
                "what": self.what,
                "total_ms": ms(total),
                "steps_ms": steps,
            }),
        );
    }
}

/// A named piece of a quit, run by [`stop_together`].
pub type Piece<'a> = (&'static str, Pin<Box<dyn Future<Output = ()> + Send + 'a>>);

/// How [`stop_together`] went.
#[derive(Debug, Default)]
pub struct Stopped {
    /// Each piece that ended, and how long it took
    pub ended: Vec<(&'static str, Duration)>,
    /// The pieces still going at the deadline, which were dropped
    pub unfinished: Vec<&'static str>,
}

/// Run `pieces` at the same time and wait for them until `deadline`.
/// They take as long as the slowest of them, not the sum, and one that
/// hangs costs no more than the deadline: it is dropped then and named
/// in [`Stopped::unfinished`].
pub async fn stop_together(deadline: tokio::time::Instant, pieces: Vec<Piece<'_>>) -> Stopped {
    let runs = pieces.into_iter().map(|(name, piece)| async move {
        let started = tokio::time::Instant::now();
        let ended = tokio::time::timeout_at(deadline, piece).await.is_ok();
        (name, started.elapsed(), ended)
    });
    let mut stopped = Stopped::default();
    for (name, took, ended) in futures_util::future::join_all(runs).await {
        if ended {
            stopped.ended.push((name, took));
        } else {
            warn!(piece = name, "Quitting before this part stopped");
            stopped.unfinished.push(name);
        }
    }
    stopped
}

/// A hard limit on a quit: once armed, the process exits when the limit
/// passes, unless the guard was dropped first. It runs on a thread of
/// its own, so a stuck runtime or a blocked main thread can't hold it.
#[derive(Debug)]
pub struct QuitLimit {
    disarm: Option<mpsc::Sender<()>>,
    watcher: Option<std::thread::JoinHandle<()>>,
}

impl QuitLimit {
    /// Exit the process with status 0 once `limit` passes, unless the
    /// returned guard is dropped first.
    #[must_use]
    pub fn arm(limit: Duration) -> Self {
        Self::arm_with(limit, move || {
            warn!(limit_ms = ms(limit), "Quitting took too long; exiting now");
            crate::app_log::swarm::record(
                "quit_limit",
                serde_json::json!({ "limit_ms": ms(limit) }),
            );
            std::process::exit(0);
        })
    }

    /// Run `on_expiry` once `limit` passes, unless the returned guard is
    /// dropped first.
    pub fn arm_with(limit: Duration, on_expiry: impl FnOnce() + Send + 'static) -> Self {
        let (disarm, disarmed) = mpsc::channel::<()>();
        let watcher = std::thread::Builder::new()
            .name("aura-quit-limit".to_string())
            .spawn(move || {
                if let Err(RecvTimeoutError::Timeout) = disarmed.recv_timeout(limit) {
                    on_expiry();
                }
            });
        match watcher {
            Ok(watcher) => Self {
                disarm: Some(disarm),
                watcher: Some(watcher),
            },
            Err(error) => {
                warn!(%error, "No time limit on quitting: its thread did not start");
                Self {
                    disarm: None,
                    watcher: None,
                }
            }
        }
    }
}

impl Drop for QuitLimit {
    fn drop(&mut self) {
        // Closing the channel wakes the watcher at once, without firing.
        drop(self.disarm.take());
        if let Some(watcher) = self.watcher.take() {
            let _ = watcher.join();
        }
    }
}

#[cfg(test)]
mod tests;
