//! The desktop app under a supervisor. `aura` opening the window runs
//! itself again as a child and stays behind to watch it: a child that
//! crashed (a panic, a fatal signal, the out-of-memory killer) or that
//! the freeze watchdog ended is started again, after a pause that grows
//! with each crash close behind the last. Closing the window, Ctrl+C or
//! a stop asked of either process ends both.
//!
//! # Invariants
//!
//! - The supervisor runs no app of its own (no window, runtime, queue or
//!   cloud claim), so one app runs at a time; the child has
//!   [`SUPERVISED`] set and supervises nothing.
//! - A child that ends within [`SETTLE`] of starting is not started
//!   again: that is a start that fails, not a crash.
//! - At most [`MAX_CRASHES`] restarts in [`CRASH_WINDOW`]; past them the
//!   supervisor exits as the child did.
//! - `AURA_SUPERVISE=0` runs the app without one.
//! - Each restart and each giving up is a swarm journal record
//!   (`app_restart`, `app_gave_up`); the supervisor writes nothing else,
//!   not even to stderr, which may be a terminal that no longer reads.

use aura_app::app_log::watchdog::{FROZE_EXIT, SUPERVISED};
use std::process::ExitCode;
use std::time::{Duration, Instant};

/// `0` here runs the app without a supervisor.
const SWITCH: &str = "AURA_SUPERVISE";
/// A child that ends sooner than this after starting failed to start.
const SETTLE: Duration = Duration::from_secs(20);
/// Restarts allowed within [`CRASH_WINDOW`].
const MAX_CRASHES: usize = 5;
const CRASH_WINDOW: Duration = Duration::from_secs(10 * 60);
/// The pause before the first restart; it doubles with each crash in
/// [`CRASH_WINDOW`], up to [`LONGEST_PAUSE`].
const FIRST_PAUSE: Duration = Duration::from_secs(2);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// Run the desktop app as a supervised child and return the exit code to
/// end with, or `None` when this process should run the app itself: it is
/// the child, supervision is off, or no child could be started.
#[must_use]
pub fn parent() -> Option<ExitCode> {
    if std::env::var_os(SUPERVISED).is_some() || std::env::var(SWITCH).is_ok_and(|v| v == "0") {
        return None;
    }
    unix::parent()
}

/// How a child ended, as far as starting it again goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    /// Closed, or stopped by someone: the supervisor ends too
    Quit,
    /// Crashed or froze: started again
    Crash,
    /// Ended as it started: not started again
    Failed,
}

/// How a child that exited with `code` or was killed by `signal` ended,
/// given whether the supervisor was asked to stop and how long it ran.
fn end_of(code: Option<i32>, signal: Option<i32>, asked: bool, ran: Duration) -> End {
    if asked || code == Some(0) || signal.is_some_and(unix::is_stop) {
        End::Quit
    } else if code == Some(FROZE_EXIT) || ran >= SETTLE {
        End::Crash
    } else {
        End::Failed
    }
}

/// How a crashed child ended, as its supervisor member says it: "after it
/// froze", "after it panicked".
#[cfg_attr(not(unix), allow(dead_code))]
fn how_it_ended(code: Option<i32>, signal: Option<i32>) -> String {
    match (code, signal) {
        (Some(FROZE_EXIT), _) => "froze".to_string(),
        (Some(101), _) => "panicked".to_string(),
        (Some(code), _) => format!("exited with {code}"),
        (None, Some(9)) => "was killed (out of memory?)".to_string(),
        (None, Some(signal)) => format!("crashed (signal {signal})"),
        (None, None) => "ended".to_string(),
    }
}

/// The exit code that passes on how a child ended: its own, or 128 plus
/// the signal that killed it, as a shell has it.
fn passed(code: Option<i32>, signal: Option<i32>) -> u8 {
    let code = code.unwrap_or_else(|| 128 + signal.unwrap_or(0));
    u8::try_from(code).unwrap_or(1)
}

/// The crashes in the last [`CRASH_WINDOW`].
#[derive(Debug, Default)]
struct Crashes(Vec<Instant>);

impl Crashes {
    /// The pause before starting again after a crash at `now`, or `None`
    /// past [`MAX_CRASHES`] in [`CRASH_WINDOW`].
    fn pause(&mut self, now: Instant) -> Option<Duration> {
        self.0
            .retain(|at| now.saturating_duration_since(*at) < CRASH_WINDOW);
        if self.0.len() >= MAX_CRASHES {
            return None;
        }
        let doublings = u32::try_from(self.0.len()).unwrap_or(u32::MAX).min(8);
        self.0.push(now);
        Some(
            FIRST_PAUSE
                .saturating_mul(1 << doublings)
                .min(LONGEST_PAUSE),
        )
    }

    fn count(&self) -> usize {
        self.0.len()
    }
}

#[cfg(unix)]
mod unix {
    use super::{end_of, how_it_ended, passed, Crashes, End, SUPERVISED};
    use aura_app::app_log::watchdog::{LAST_END, RESTARTED_AT, RESTARTS, STARTED_AT};
    use rustix::process::{kill_process, Pid, Signal};
    use serde_json::json;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, ExitCode, ExitStatus};
    use std::time::{Duration, Instant};
    use tokio::signal::unix::{signal, SignalKind};

    /// How often the child is looked at.
    const POLL: Duration = Duration::from_millis(250);

    pub(super) fn is_stop(signal: i32) -> bool {
        [Signal::TERM, Signal::INT, Signal::HUP]
            .iter()
            .any(|stop| stop.as_raw() == signal)
    }

    pub(super) fn parent() -> Option<ExitCode> {
        let exe = exe()?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .ok()?;
        let started = now_ms();
        let child = spawn(&exe, started, None).ok()?;
        let home = aura_config::AuraHome::resolve().ok().map(|home| home.path);
        let supervisor = Supervisor { exe, home, started };
        Some(runtime.block_on(supervisor.run(child)))
    }

    /// This binary: Linux names one replaced since it started
    /// `<path> (deleted)`, and the path holds the new build.
    fn exe() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let replaced = exe
            .to_str()
            .and_then(|path| path.strip_suffix(" (deleted)"))
            .map(PathBuf::from);
        Some(replaced.unwrap_or(exe))
    }

    /// Now, in Unix milliseconds.
    fn now_ms() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_millis())
    }

    /// Start the app for a supervisor that started at `started` (Unix
    /// ms); `again` is how many times it was started again and how its
    /// last run ended, which its supervisor instance shows.
    fn spawn(exe: &Path, started: u128, again: Option<(u32, &str)>) -> std::io::Result<Child> {
        let mut command = Command::new(exe);
        command
            .args(std::env::args_os().skip(1))
            .env(SUPERVISED, "1")
            .env(STARTED_AT, started.to_string());
        if let Some((restarts, how)) = again {
            command
                .env(RESTARTS, restarts.to_string())
                .env(LAST_END, how)
                .env(RESTARTED_AT, now_ms().to_string());
        }
        command.spawn()
    }

    /// The stop signals the supervisor takes and passes on to its child.
    struct Stops(Vec<(Signal, tokio::signal::unix::Signal)>);

    impl Stops {
        fn new() -> Self {
            let kinds = [
                (Signal::TERM, SignalKind::terminate()),
                (Signal::INT, SignalKind::interrupt()),
                (Signal::HUP, SignalKind::hangup()),
            ];
            Self(
                kinds
                    .into_iter()
                    .filter_map(|(sig, kind)| Some((sig, signal(kind).ok()?)))
                    .collect(),
            )
        }

        /// The next stop signal to come.
        async fn next(&mut self) -> Signal {
            if self.0.is_empty() {
                return std::future::pending().await;
            }
            let waits = self.0.iter_mut().map(|(sig, stream)| {
                Box::pin(async move {
                    stream.recv().await;
                    *sig
                })
            });
            futures::future::select_all(waits).await.0
        }
    }

    /// What the supervisor hears while its child runs: stop signals, and
    /// the child ending (`SIGCHLD`; `None` when it can't be heard).
    struct Watch {
        stops: Stops,
        exits: Option<tokio::signal::unix::Signal>,
    }

    impl Watch {
        fn new() -> Self {
            Self {
                stops: Stops::new(),
                exits: signal(SignalKind::child()).ok(),
            }
        }
    }

    struct Supervisor {
        exe: PathBuf,
        home: Option<PathBuf>,
        /// When it started, in Unix milliseconds
        started: u128,
    }

    impl Supervisor {
        async fn run(&self, mut child: Child) -> ExitCode {
            let mut watch = Watch::new();
            let mut crashes = Crashes::default();
            let mut restarts = 0;
            loop {
                let started = Instant::now();
                let Ok((status, asked)) = wait(&mut child, &mut watch, POLL).await else {
                    return ExitCode::FAILURE;
                };
                let (code, signal) = (
                    status.code(),
                    std::os::unix::process::ExitStatusExt::signal(&status),
                );
                let ran = started.elapsed();
                let exit = ExitCode::from(passed(code, signal));
                let why = match end_of(code, signal, asked, ran) {
                    End::Quit => return exit,
                    End::Failed => "it ended as it started",
                    End::Crash => match crashes.pause(Instant::now()) {
                        Some(pause) => {
                            self.journal(
                                "app_restart",
                                status,
                                ran,
                                json!({
                                    "how": how_it_ended(code, signal),
                                    "pause_s": pause.as_secs(),
                                    "crashes_10m": crashes.count(),
                                }),
                            );
                            tokio::select! {
                                () = tokio::time::sleep(pause) => {}
                                _ = watch.stops.next() => return exit,
                            }
                            restarts += 1;
                            match self.again(restarts, &how_it_ended(code, signal)) {
                                Ok(next) => {
                                    child = next;
                                    continue;
                                }
                                Err(_) => "it could not be started again",
                            }
                        }
                        None => "it crashed too often",
                    },
                };
                self.journal("app_gave_up", status, ran, json!({"why": why}));
                return exit;
            }
        }

        /// Start the app again, the `restarts`th time, after it `how` ended.
        fn again(&self, restarts: u32, how: &str) -> std::io::Result<Child> {
            spawn(&self.exe, self.started, Some((restarts, how)))
        }

        fn journal(&self, event: &str, status: ExitStatus, ran: Duration, more: serde_json::Value) {
            let Some(home) = &self.home else {
                return;
            };
            let mut fields = json!({
                "code": status.code(),
                "signal": std::os::unix::process::ExitStatusExt::signal(&status),
                "ran_s": ran.as_secs(),
                "supervisor_pid": std::process::id(),
            });
            if let (Some(fields), serde_json::Value::Object(more)) = (fields.as_object_mut(), more)
            {
                fields.extend(more);
            }
            aura_app::app_log::swarm::record_in(home, event, fields);
        }
    }

    /// Wait for `child` to end, passing on each stop signal that comes
    /// meanwhile; with whether one came. A child that ends is seen at
    /// once through `watch.exits` (`SIGCHLD`), else at the next `poll`.
    async fn wait(
        child: &mut Child,
        watch: &mut Watch,
        poll: Duration,
    ) -> std::io::Result<(ExitStatus, bool)> {
        let mut asked = false;
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok((status, asked));
            }
            tokio::select! {
                () = tokio::time::sleep(poll) => {}
                () = a_child_ended(&mut watch.exits) => {}
                sig = watch.stops.next() => {
                    asked = true;
                    let _ = kill_process(Pid::from_child(child), sig);
                }
            }
        }
    }

    /// A child of this process ended (or `exits` can't say: never).
    async fn a_child_ended(exits: &mut Option<tokio::signal::unix::Signal>) {
        let ended = match exits {
            Some(exits) => exits.recv().await.is_some(),
            None => false,
        };
        if !ended {
            std::future::pending::<()>().await;
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[tokio::test]
        async fn a_child_that_ends_is_seen_at_once_not_at_the_next_poll() {
            let mut watch = Watch {
                stops: Stops(Vec::new()),
                exits: signal(SignalKind::child()).ok(),
            };
            let mut child = Command::new("sleep").arg("0.2").spawn().unwrap();
            let started = Instant::now();

            let (status, asked) = wait(&mut child, &mut watch, Duration::from_secs(3600))
                .await
                .unwrap();

            assert!(status.success());
            assert!(!asked);
            assert!(started.elapsed() < Duration::from_secs(30));
        }
    }
}

#[cfg(not(unix))]
mod unix {
    pub(super) fn is_stop(_signal: i32) -> bool {
        false
    }

    pub(super) fn parent() -> Option<std::process::ExitCode> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: fn(u64) -> Duration = Duration::from_secs;

    #[test]
    fn a_window_closed_or_a_stop_asked_ends_the_supervisor_too() {
        assert_eq!(end_of(Some(0), None, false, S(3600)), End::Quit);
        assert_eq!(end_of(Some(1), None, true, S(3600)), End::Quit);
        assert_eq!(end_of(None, Some(15), false, S(3600)), End::Quit, "SIGTERM");
        assert_eq!(end_of(None, Some(2), false, S(3600)), End::Quit, "SIGINT");
    }

    #[test]
    fn a_crash_a_kill_or_a_freeze_is_started_again() {
        assert_eq!(
            end_of(Some(101), None, false, S(600)),
            End::Crash,
            "a panic"
        );
        assert_eq!(
            end_of(None, Some(9), false, S(600)),
            End::Crash,
            "OOM killer"
        );
        assert_eq!(end_of(None, Some(11), false, S(600)), End::Crash, "SIGSEGV");
        assert_eq!(end_of(Some(FROZE_EXIT), None, false, S(5)), End::Crash);
    }

    #[test]
    fn an_app_that_ends_as_it_starts_is_not_started_again() {
        assert_eq!(end_of(Some(1), None, false, S(2)), End::Failed);
        assert_eq!(end_of(None, Some(6), false, S(2)), End::Failed);
    }

    #[test]
    fn how_a_crash_ended_reads_as_its_member_says_it() {
        assert_eq!(how_it_ended(Some(FROZE_EXIT), None), "froze");
        assert_eq!(how_it_ended(Some(101), None), "panicked");
        assert_eq!(how_it_ended(None, Some(11)), "crashed (signal 11)");
        assert!(how_it_ended(None, Some(9)).contains("out of memory"));
    }

    #[test]
    fn the_exit_passed_on_is_the_childs_or_128_and_its_signal() {
        assert_eq!(passed(Some(3), None), 3);
        assert_eq!(passed(None, Some(9)), 137);
        assert_eq!(passed(Some(300), None), 1);
    }

    #[test]
    fn restarts_pause_longer_each_time_and_stop_past_the_cap() {
        let start = Instant::now();
        let mut crashes = Crashes::default();
        let pauses: Vec<_> = (0..6).map(|n| crashes.pause(start + S(n))).collect();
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
            crashes.pause(start + CRASH_WINDOW + S(5)),
            Some(S(2)),
            "the old crashes are past the window"
        );
    }
}
