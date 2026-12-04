//! The build and test checks an entry must pass before it lands.
//!
//! A check runs as `sh -c <command>` in the queue's worktree, in a process
//! group of its own on Unix. Whenever the check ends, or its future is
//! dropped (the processor shut down, or the entry's own time limit cut
//! it off), a [`GroupGuard`] kills that whole group, so nothing it started
//! (cargo, its rustc and test processes) keeps running in the worktree. Its output
//! goes to a log file rather than memory; only the end of it is read back
//! for a failure's reason.

use std::io::SeekFrom;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::process::{Child, Command};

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

/// Run `command` through `sh -c` in `dir`, within `timeout`, writing its
/// output to `log` (replaced), with `env` set. On a merge onto a target
/// commit, `env` holds it as [`BASE_ENV`]: the changes it checks are
/// `<base>..HEAD`. A batch's tip is a merge with its last entry only, so
/// `HEAD^1..HEAD` would miss the entries before it.
///
/// # Errors
/// The command couldn't start, exited non-zero, or ran past `timeout`
/// (its whole process group is killed).
pub async fn run_check_on(
    dir: &Path,
    command: &str,
    timeout: Duration,
    log: &Path,
    env: &[(String, String)],
) -> Result<(), CheckFailure> {
    let failure = |reason: String| CheckFailure {
        command: command.to_string(),
        reason,
        timed_out: false,
        exited: false,
    };
    let mut child = spawn(dir, command, log, env)
        .await
        .map_err(|e| failure(format!("could not start: {e}")))?;
    // Dropped on every way out of here, a cancelled future included.
    let group = GroupGuard::of(&child);
    let status = match tokio::time::timeout(timeout, child.wait()).await {
        Ok(Ok(status)) => status,
        Ok(Err(e)) => return Err(failure(format!("could not wait for it: {e}"))),
        Err(_) => {
            drop(group);
            // Already dead is fine: the group kill got it; this reaps sh.
            let _ = child.kill().await;
            let reason = format!(
                "check timed out after {}; its processes were killed. Its output ended:\n{}",
                span(timeout),
                tail(&read_tail(log).await)
            );
            return Err(CheckFailure {
                timed_out: true,
                ..failure(reason)
            });
        }
    };
    // Whatever the shell left running in the background goes with it.
    drop(group);
    if status.success() {
        return Ok(());
    }
    let code = status
        .code()
        .map_or_else(|| "a signal".to_string(), |code| format!("exit {code}"));
    Err(CheckFailure {
        exited: true,
        ..failure(format!(
            "ended with {code}:\n{}",
            tail(&read_tail(log).await)
        ))
    })
}

async fn spawn(
    dir: &Path,
    command: &str,
    log: &Path,
    env: &[(String, String)],
) -> std::io::Result<Child> {
    let out = tokio::fs::File::create(log).await?.into_std().await;
    let err = out.try_clone()?;
    let mut child = check_command(dir, command, env);
    child
        .stdin(Stdio::null())
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .kill_on_drop(true);
    #[cfg(unix)]
    child.process_group(0);
    spawn_lowered(&mut child)
}

/// `sh -c <command>` in `dir` with `env` set. The queue's own variables
/// ([`BASE_ENV`], [`BATCH_ENV`], [`TIP_ENV`], [`TESTS_ENV`]) come only
/// from `env`, never from the
/// queue's process: a queue that itself runs as a batch's check would
/// otherwise tell every check it runs, a lone entry's too, that it tests
/// a batch, onto that outer batch's base.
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
fn tail(text: &str) -> String {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    let start = lines.len().saturating_sub(TAIL_LINES);
    let kept = lines.get(start..).unwrap_or_default().join("\n");
    let skip = kept.chars().count().saturating_sub(TAIL_CHARS);
    kept.chars().skip(skip).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn check(
        command: &str,
        timeout: Duration,
    ) -> (Result<(), CheckFailure>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("check.log");
        (
            run_check_on(dir.path(), command, timeout, &log, &[]).await,
            dir,
        )
    }

    #[tokio::test]
    async fn a_passing_check_is_ok() {
        assert_eq!(check("true", Duration::from_secs(10)).await.0, Ok(()));
    }

    #[tokio::test]
    async fn a_failing_check_says_how_it_ended_with_its_output() {
        let failure = check("echo boom; echo bang >&2; exit 3", Duration::from_secs(10))
            .await
            .0
            .unwrap_err();
        assert!(failure.reason.contains("exit 3"), "{}", failure.reason);
        assert!(failure.reason.contains("boom"), "{}", failure.reason);
        assert!(failure.reason.contains("bang"), "{}", failure.reason);
    }

    #[tokio::test]
    async fn a_check_running_too_long_times_out() {
        let failure = check("echo waiting; sleep 5", Duration::from_millis(100))
            .await
            .0
            .unwrap_err();
        assert!(failure.timed_out);
        assert!(!failure.exited, "no verdict of its own");
        assert!(
            failure.reason.starts_with("check timed out after 100 ms"),
            "{}",
            failure.reason
        );
        assert!(failure.reason.contains("waiting"), "{}", failure.reason);
    }

    #[tokio::test]
    async fn a_check_that_fails_in_time_did_not_time_out() {
        let failure = check("exit 1", Duration::from_secs(10))
            .await
            .0
            .unwrap_err();
        assert!(!failure.timed_out);
        assert!(failure.exited, "its own verdict");
    }

    #[test]
    fn a_time_limit_reads_in_minutes_seconds_or_milliseconds() {
        for (limit, said) in [
            (Duration::from_secs(45 * 60), "45 min"),
            (Duration::from_secs(60 * 60), "60 min"),
            (Duration::from_secs(90), "90 s"),
            (Duration::from_secs(1), "1 s"),
            (Duration::from_millis(250), "250 ms"),
        ] {
            assert_eq!(span(limit), said);
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_timeout_kills_what_the_check_started_too() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("still-running");
        // The shell starts a child that would write the marker later.
        let command = format!("(sleep 1; touch {}) & wait", marker.display());
        let log = dir.path().join("check.log");
        let failed =
            run_check_on(dir.path(), &command, Duration::from_millis(100), &log, &[]).await;
        assert!(failed.is_err());
        tokio::time::sleep(Duration::from_millis(1_500)).await;
        assert!(!marker.exists(), "the check's child outlived its timeout");
    }

    #[tokio::test]
    async fn only_the_end_of_a_long_output_is_kept() {
        let failure = check("seq 1 200000; exit 1", Duration::from_secs(30))
            .await
            .0
            .unwrap_err();
        assert!(failure.reason.ends_with("200000"), "{}", failure.reason);
        assert!(failure.reason.len() < TAIL_CHARS + 100);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_check_whose_future_is_dropped_takes_its_processes_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("still-running");
        let command = format!("(sleep 1; touch {}) & wait", marker.display());
        let log = dir.path().join("check.log");
        // Like a shutdown or the entry's time limit: the check's future is
        // dropped while it runs, its own timeout far away.
        let cut = tokio::time::timeout(
            Duration::from_millis(100),
            run_check_on(dir.path(), &command, Duration::from_secs(60), &log, &[]),
        )
        .await;
        assert!(cut.is_err(), "the check was cut off");
        tokio::time::sleep(Duration::from_millis(1_500)).await;
        assert!(
            !marker.exists(),
            "the check's child outlived its dropped future"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn what_a_passing_check_left_in_the_background_is_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("still-running");
        let command = format!("(sleep 1; touch {}) >/dev/null 2>&1 &", marker.display());
        let log = dir.path().join("check.log");
        let passed = run_check_on(dir.path(), &command, Duration::from_secs(10), &log, &[]).await;
        assert_eq!(passed, Ok(()));
        tokio::time::sleep(Duration::from_millis(1_500)).await;
        assert!(!marker.exists(), "a background child outlived its check");
    }

    /// What `command` sets `name` to: `Some(None)` when it removes it,
    /// `None` when it leaves it as the process has it.
    fn set_to(command: &Command, name: &str) -> Option<Option<String>> {
        command
            .as_std()
            .get_envs()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.map(|v| v.to_string_lossy().into_owned()))
    }

    #[test]
    fn the_queues_variables_come_only_from_the_queue() {
        let dir = Path::new(".");
        let unset = check_command(dir, "true", &[]);
        for name in [BASE_ENV, BATCH_ENV] {
            assert_eq!(set_to(&unset, name), Some(None), "{name} not cleared");
        }
        let env = [
            (BATCH_ENV.to_string(), "1".to_string()),
            (BASE_ENV.to_string(), "abc".to_string()),
        ];
        let set = check_command(dir, "true", &env);
        assert_eq!(set_to(&set, BATCH_ENV), Some(Some("1".to_string())));
        assert_eq!(set_to(&set, BASE_ENV), Some(Some("abc".to_string())));
    }

    #[test]
    fn tail_keeps_the_last_lines() {
        let text: String = (0..100).map(|n| format!("line {n}\n")).collect();
        let kept = tail(&text);
        assert!(kept.starts_with("line 70"));
        assert!(kept.ends_with("line 99"));
    }
}
