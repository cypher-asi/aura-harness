//! The build and test checks an entry must pass before it lands.
//!
//! A check runs as `sh -c <command>` in the queue's worktree, in a process
//! group of its own on Unix. Whenever the check ends, or its future is
//! dropped (the processor shut down, or the entry's own time limit cut
//! it off), a [`GroupGuard`] kills that whole group, so nothing it started
//! (cargo, its rustc and test processes) keeps running in the worktree. Its output
//! goes to a log file rather than memory; only the end of it is read back
//! for a failure's reason. It never inherits the queue's own variables
//! or the desktop supervisor's ([`check_command`]): the tests of a check
//! run by a supervised app don't take themselves for that app.
//!
//! ## Limits
//!
//! A check has two limits ([`CheckLimits`]): its whole run, and how long
//! its log may stay the same size. One that prints nothing for
//! [`CheckLimits::silence`] (a test waiting forever, a deadlock, a call
//! that never answers) is cut off as one past its whole limit is: its
//! group is killed and it fails with `timed_out`, so a batch is narrowed
//! down and an entry on its own fails once, without a rerun. Cargo prints
//! a line per crate it compiles and libtest one per test (and one for a
//! test running past 60 s), so a working check is never silent that long.

use crate::live::CheckWatch;
use aura_exec_traits::build_slots::{self, BuildSlots};
use std::io::SeekFrom;
use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::process::{Child, Command};

pub mod jail;
mod passed;
mod silence;

pub use jail::CheckJail;
pub use passed::PassedChecks;

/// How long a check may print nothing by default before it is cut off.
pub const DEFAULT_CHECK_SILENCE: Duration = Duration::from_secs(10 * 60);

/// How long a check may run, and may stay silent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckLimits {
    /// Longest the whole check may run
    pub total: Duration,
    /// Longest its log may stay the same size
    pub silence: Duration,
}

impl From<Duration> for CheckLimits {
    /// `total`, with the default silence ([`DEFAULT_CHECK_SILENCE`]).
    fn from(total: Duration) -> Self {
        Self {
            total,
            silence: DEFAULT_CHECK_SILENCE,
        }
    }
}

/// How a check's run ended, short of an error waiting for it.
enum Ended {
    /// It exited
    Exited(ExitStatus),
    /// It ran past [`CheckLimits::total`]
    TooLong,
    /// It printed nothing for [`CheckLimits::silence`]
    Silent,
}

/// The variable a check finds the target commit its merge is onto in.
pub const BASE_ENV: &str = "AURA_QUEUE_BASE";
/// The variable that is `1` while a check tests a batch of entries: it
/// should then run every test rather than stop at the first failure, so
/// the batch's bisection sees which entries break what.
pub const BATCH_ENV: &str = "AURA_QUEUE_BATCH";
/// The variable naming the commit whose changes pick what a check covers,
/// when it isn't `HEAD`: the diagnosis runs failing tests on the plain
/// target over what the entry's merge picked ([`crate::integrate`]).
pub const TIP_ENV: &str = "AURA_QUEUE_TIP";
/// The variable naming the only tests a test check runs, space-separated:
/// the failing tests the diagnosis runs again on the plain target.
pub const TESTS_ENV: &str = "AURA_QUEUE_TESTS";
/// Lines of a failed check's output kept for its reason.
const TAIL_LINES: usize = 30;
/// Characters of a failed check's output kept for its reason.
const TAIL_CHARS: usize = 4_000;
/// Bytes read back from the end of a check's log.
const TAIL_BYTES: u64 = 16 * 1024;

/// Why a check didn't pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckFailure {
    /// The command that failed
    pub command: String,
    /// What happened, with the end of its output
    pub reason: String,
    /// It ran past its time limit and was killed
    pub timed_out: bool,
    /// It ran to its end and exited with a failure: the check's own
    /// verdict, not a check that couldn't start, be waited for or finish
    pub exited: bool,
}

/// Run `command` through `sh -c` in `dir`, within `limits` (a bare
/// [`Duration`] is the whole limit, with the default silence), writing
/// its output to `log` (replaced), with `env` set. On a merge onto a
/// target commit, `env` holds it as [`BASE_ENV`]: the changes it checks
/// are `<base>..HEAD`. A batch's tip is a merge with its last entry only,
/// so `HEAD^1..HEAD` would miss the entries before it.
///
/// # Errors
/// The command couldn't start, exited non-zero, ran past its whole
/// limit or printed nothing for its silence limit (either way its whole
/// process group is killed, and the failure is `timed_out`).
pub async fn run_check_on(
    dir: &Path,
    command: &str,
    limits: impl Into<CheckLimits>,
    log: &Path,
    env: &[(String, String)],
) -> Result<(), CheckFailure> {
    run_check_watched(dir, (command, limits.into()), (log, env), None, None).await
}

/// [`run_check_on`], in `jail` when there is one ([`jail`]): the check
/// then runs as the build user on the jail's clone of `dir`'s commit,
/// without network.
///
/// # Errors
/// As [`run_check_on`]; a jail that can't run the check is a check that
/// couldn't start.
pub async fn run_check_in(
    jail: Option<&CheckJail>,
    dir: &Path,
    (command, limits): (&str, CheckLimits),
    log: &Path,
    env: &[(String, String)],
) -> Result<(), CheckFailure> {
    run_check_watched(dir, (command, limits), (log, env), None, jail).await
}

/// [`run_check_on`], telling `watch` the process group the check leads
/// once it started, for the run's heartbeat ([`crate::live`]). A check
/// run here rather than in a jail is one of this computer's builds: it
/// first takes a build slot ([`aura_exec_traits::build_slots`]) when the
/// app caps them, before its limits start counting.
///
/// # Errors
/// As [`run_check_on`].
pub(crate) async fn run_check_watched(
    dir: &Path,
    check: (&str, CheckLimits),
    out: (&Path, &[(String, String)]),
    watch: Option<&CheckWatch>,
    jail: Option<&CheckJail>,
) -> Result<(), CheckFailure> {
    let slots = build_slots::enabled().filter(|_| jail.is_none());
    run_check_slotted(dir, check, out, (watch, jail), slots).await
}

/// [`run_check_watched`], under one of `slots` when given: the slot is
/// held until the check ended, and the check is told it runs under one.
async fn run_check_slotted(
    dir: &Path,
    check: (&str, CheckLimits),
    (log, env): (&Path, &[(String, String)]),
    watching: (Option<&CheckWatch>, Option<&CheckJail>),
    slots: Option<&BuildSlots>,
) -> Result<(), CheckFailure> {
    let Some(slots) = slots else {
        return run_check_now(dir, check, (log, env), watching).await;
    };
    let _slot = slots
        .acquire(build_slots::MAX_WAIT, tokio::time::sleep)
        .await;
    let mut env = env.to_vec();
    env.push((build_slots::HELD_ENV.to_string(), "1".to_string()));
    run_check_now(dir, check, (log, &env), watching).await
}

/// Start the check and wait for it: [`run_check_watched`] once it has
/// its build slot, if it takes one.
async fn run_check_now(
    dir: &Path,
    (command, limits): (&str, CheckLimits),
    (log, env): (&Path, &[(String, String)]),
    (watch, jail): (Option<&CheckWatch>, Option<&CheckJail>),
) -> Result<(), CheckFailure> {
    let failure = |reason: String| CheckFailure {
        command: command.to_string(),
        reason,
        timed_out: false,
        exited: false,
    };
    let (mut child, unit) = match spawn(dir, (command, limits.total), (log, env), jail).await {
        Ok(started) => started,
        Err(e) => {
            let said = tail(&read_tail(log).await);
            return Err(failure(format!("could not start: {e}\n{said}")));
        }
    };
    if let (Some(watch), Some(group)) = (watch, child.id()) {
        watch.started(group);
    }
    // Dropped on every way out of here, a cancelled future included.
    let group = GroupGuard::of(&child);
    let ended = tokio::select! {
        waited = tokio::time::timeout(limits.total, child.wait()) => match waited {
            Ok(Ok(status)) => Ended::Exited(status),
            Ok(Err(e)) => return Err(failure(format!("could not wait for it: {e}"))),
            Err(_) => Ended::TooLong,
        },
        () = silence::watch(log, limits.silence) => Ended::Silent,
    };
    // Whatever the shell left running in the background goes with it.
    drop(group);
    let status = match ended {
        Ended::Exited(status) => {
            unit.finished();
            status
        }
        Ended::TooLong => {
            let why = format!("check timed out after {}", span(limits.total));
            return Err(cut_off(&mut child, log, why, failure).await);
        }
        Ended::Silent => {
            let why = format!("check printed nothing for {}", span(limits.silence));
            return Err(cut_off(&mut child, log, why, failure).await);
        }
    };
    if status.success() {
        return Ok(());
    }
    Err(exited(status, log, failure).await)
}

/// The failure of a check that exited with `status`, a failure: its own
/// verdict, with the end of its output.
async fn exited(
    status: ExitStatus,
    log: &Path,
    failure: impl Fn(String) -> CheckFailure,
) -> CheckFailure {
    let code = status
        .code()
        .map_or_else(|| "a signal".to_string(), |code| format!("exit {code}"));
    CheckFailure {
        exited: true,
        ..failure(format!(
            "ended with {code}:\n{}",
            tail(&read_tail(log).await)
        ))
    }
}

/// The failure of a check cut off for `why`, once its group was killed:
/// reaps the shell and quotes the end of its output.
async fn cut_off(
    child: &mut Child,
    log: &Path,
    why: String,
    failure: impl Fn(String) -> CheckFailure,
) -> CheckFailure {
    // Already dead is fine: the group kill got it; this reaps sh.
    let _ = child.kill().await;
    let reason = format!(
        "{why}; its processes were killed. Its output ended:\n{}",
        tail(&read_tail(log).await)
    );
    CheckFailure {
        timed_out: true,
        ..failure(reason)
    }
}

/// Start the check: `sh -c` in `dir`, or the jail's unit for it. The
/// log is replaced; a jail's prepare step writes to it first.
async fn spawn(
    dir: &Path,
    (command, limit): (&str, Duration),
    (log, env): (&Path, &[(String, String)]),
    jail: Option<&CheckJail>,
) -> Result<(Child, jail::UnitGuard), String> {
    let opened = |e: std::io::Error| format!("opening {}: {e}", log.display());
    let out = tokio::fs::File::create(log)
        .await
        .map_err(opened)?
        .into_std()
        .await;
    let (mut child, unit) = match jail {
        Some(jail) => jail.start(dir, (command, limit), env, &out).await?,
        None => (check_command(dir, command, env), jail::UnitGuard::none()),
    };
    let err = out.try_clone().map_err(opened)?;
    child
        .stdin(Stdio::null())
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .kill_on_drop(true);
    #[cfg(unix)]
    child.process_group(0);
    let child = spawn_lowered(&mut child).map_err(|e| e.to_string())?;
    Ok((child, unit))
}

/// `sh -c <command>` in `dir` with `env` set. The queue's own variables
/// ([`BASE_ENV`], [`BATCH_ENV`], [`TIP_ENV`], [`TESTS_ENV`]) come only
/// from `env`, never from the
/// queue's process: a queue that itself runs as a batch's check would
/// otherwise tell every check it runs, a lone entry's too, that it tests
/// a batch, onto that outer batch's base. The desktop supervisor's
/// variables ([`aura_exec_traits::supervisor_env`]) are removed too: a
/// test run by a supervised app would otherwise see a supervisor no test
/// set up, and pass in CI but fail in the queue.
fn check_command(dir: &Path, command: &str, env: &[(String, String)]) -> Command {
    let mut child = Command::new("sh");
    child
        .arg("-c")
        .arg(command)
        .current_dir(dir)
        .env_remove(BASE_ENV)
        .env_remove(BATCH_ENV)
        .env_remove(TIP_ENV)
        .env_remove(TESTS_ENV)
        // A stale snapshot fails the check instead of writing a new one
        // (`.snap.new`) and passing.
        .env("INSTA_UPDATE", "no")
        .env("CI", "true");
    for name in aura_exec_traits::supervisor_env::supervisor_vars() {
        child.env_remove(name);
    }
    child.envs(env.iter().map(|(key, value)| (key, value)));
    child
}

/// Start `command` at the CPU priority of the commands agents run
/// ([`aura_exec_traits::priority`]), below the app's own work.
pub(crate) fn spawn_lowered(command: &mut Command) -> std::io::Result<Child> {
    let runtime = tokio::runtime::Handle::current();
    aura_exec_traits::priority::lowered(|| {
        let _entered = runtime.enter();
        command.spawn()
    })
    .and_then(std::convert::identity)
}

/// Kills a check's process group when dropped. `kill_on_drop` alone only
/// kills the shell, not what it started.
pub(crate) struct GroupGuard {
    #[cfg(unix)]
    group: Option<rustix::process::Pid>,
}

impl GroupGuard {
    /// The guard of `child`'s group (it leads one: `process_group(0)`).
    /// Without unix process groups there is nothing to guard, and `child`
    /// goes unread.
    #[cfg_attr(not(unix), allow(unused_variables))]
    pub(crate) fn of(child: &Child) -> Self {
        Self {
            #[cfg(unix)]
            group: child
                .id()
                .and_then(|id| i32::try_from(id).ok())
                .and_then(rustix::process::Pid::from_raw),
        }
    }
}

impl Drop for GroupGuard {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(group) = self.group.take() {
            // ESRCH: the group is gone already, which is the point.
            let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
        }
    }
}

/// The last [`TAIL_BYTES`] of `log`, empty when it can't be read.
async fn read_tail(log: &Path) -> String {
    let read = async {
        let mut file = tokio::fs::File::open(log).await?;
        let len = file.metadata().await?.len();
        file.seek(SeekFrom::Start(len.saturating_sub(TAIL_BYTES)))
            .await?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).await?;
        Ok::<_, std::io::Error>(String::from_utf8_lossy(&bytes).into_owned())
    };
    read.await.unwrap_or_default()
}

/// `limit` in whole minutes, seconds or milliseconds, as a person says it.
fn span(limit: Duration) -> String {
    let secs = limit.as_secs();
    if secs >= 60 && secs.is_multiple_of(60) {
        format!("{} min", secs / 60)
    } else if secs >= 1 && limit.subsec_millis() == 0 {
        format!("{secs} s")
    } else {
        format!("{} ms", limit.as_millis())
    }
}

/// The last [`TAIL_LINES`] lines of `text`, at most [`TAIL_CHARS`]
/// characters of them.
pub(crate) fn tail(text: &str) -> String {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    let start = lines.len().saturating_sub(TAIL_LINES);
    let kept = lines.get(start..).unwrap_or_default().join("\n");
    let skip = kept.chars().count().saturating_sub(TAIL_CHARS);
    kept.chars().skip(skip).collect()
}

#[cfg(test)]
mod tests;
