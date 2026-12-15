//! A check's pulse from what its log said and its process group at a
//! moment, and how long it has gone without moving ([`Sampler`]).

use super::procs::{self, Group, Proc, TICKS};
use super::{CheckPulse, RunningTest, Watched, RUNNING_TESTS};
use std::path::Path;
use std::time::{Duration, Instant};

/// Of the wall time between two samples, the least CPU time (per mille)
/// a check's processes must use to count as moving: 2%, well above a
/// blocked process's timers, well below one compile or test at work.
const BUSY_PER_MILLE: u64 = 20;
/// Characters of a command line kept.
const COMMAND_CHARS: usize = 200;
/// Seconds a test had run when libtest first says it runs long.
const SLOW_AFTER: u64 = 60;
/// Shells, which only wait for what they started.
const SHELLS: [&str; 4] = ["sh", "bash", "dash", "zsh"];

/// The last sample of a check, to tell whether it moved since.
#[derive(Debug)]
struct Last {
    command: String,
    group: Option<u32>,
    at: Instant,
    cpu_ticks: u64,
    compiled: u32,
    finished: u32,
    /// When it last moved
    moved: Instant,
}

/// Follows one check after another across the heartbeat's samples.
#[derive(Debug, Default)]
pub(super) struct Sampler {
    last: Option<Last>,
}

impl Sampler {
    /// `watched`'s pulse, reading its process group when it has one.
    pub(super) async fn sample(&mut self, watched: &Watched) -> CheckPulse {
        let group = match watched.group {
            Some(pgid) => tokio::task::spawn_blocking(move || procs::group(pgid))
                .await
                .ok()
                .and_then(Result::ok),
            None => None,
        };
        self.pulse(watched, group.as_ref(), Instant::now())
    }

    /// `watched`'s pulse at `now`, its group read as `group` (`None` when
    /// it couldn't be).
    pub(super) fn pulse(
        &mut self,
        watched: &Watched,
        group: Option<&Group>,
        now: Instant,
    ) -> CheckPulse {
        let live: Vec<&Proc> = group
            .map(|group| group.procs.iter().filter(|p| p.state != 'Z').collect())
            .unwrap_or_default();
        let cpu_ticks = group.map_or(0, |group| group.procs.iter().map(|p| p.cpu_ticks).sum());
        let idle = self.idle(watched, cpu_ticks, now);
        let uptime = group.map_or(0, |group| group.uptime_ticks);
        CheckPulse {
            command: watched.command.clone(),
            running: running_command(&live),
            alive: group.map(|_| !live.is_empty()),
            processes: u32::try_from(live.len()).unwrap_or(u32::MAX),
            cpu_secs: cpu_ticks / TICKS,
            idle_secs: idle.as_secs(),
            compiled: watched.counts.compiled,
            tests_finished: watched.counts.finished,
            tests_running: running_tests(&live, uptime, &watched.counts.slow, now),
        }
    }

    /// How long `watched` has gone without moving at `now`, its group
    /// having used `cpu_ticks`: no CPU worth counting, no crate compiled
    /// and no test finished. A check not sampled before starts moving.
    fn idle(&mut self, watched: &Watched, cpu_ticks: u64, now: Instant) -> Duration {
        let counts = &watched.counts;
        let same = self
            .last
            .as_ref()
            .is_some_and(|last| last.command == watched.command && last.group == watched.group);
        let moved = match self.last.as_ref().filter(|_| same) {
            None => now,
            Some(last) => {
                let wall_ms =
                    u64::try_from(now.duration_since(last.at).as_millis()).unwrap_or(u64::MAX);
                let cpu_ms = cpu_ticks.saturating_sub(last.cpu_ticks) * (1000 / TICKS);
                let busy = cpu_ms > 0 && cpu_ms * 1000 >= wall_ms * BUSY_PER_MILLE;
                let counted = counts.compiled != last.compiled || counts.finished != last.finished;
                if busy || counted {
                    now
                } else {
                    last.moved
                }
            }
        };
        self.last = Some(Last {
            command: watched.command.clone(),
            group: watched.group,
            at: now,
            cpu_ticks,
            compiled: counts.compiled,
            finished: counts.finished,
            moved,
        });
        now.duration_since(moved)
    }
}

/// What runs in the check now: its first cargo command (the one the
/// check's script ran), else its newest process that isn't a shell.
fn running_command(live: &[&Proc]) -> Option<String> {
    let cargo = live
        .iter()
        .filter(|p| p.comm.starts_with("cargo"))
        .min_by_key(|p| p.start_ticks);
    let newest = || {
        live.iter()
            .filter(|p| !SHELLS.contains(&p.comm.as_str()))
            .max_by_key(|p| p.start_ticks)
    };
    cargo.or_else(newest).map(|p| command_line(p))
}

/// `process`'s command line, its program by file name, cut to
/// [`COMMAND_CHARS`].
fn command_line(process: &Proc) -> String {
    let mut args = process.args.iter();
    let program = args.next().map_or_else(
        || process.comm.clone(),
        |program| file_name(program).to_string(),
    );
    let line = std::iter::once(program)
        .chain(args.cloned())
        .collect::<Vec<_>>()
        .join(" ");
    let mut chars = line.chars();
    let mut kept: String = chars.by_ref().take(COMMAND_CHARS).collect();
    if chars.next().is_some() {
        kept.push('…');
    }
    kept
}

fn file_name(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
}

/// The tests running in `live` at `uptime` (ticks since boot), and the
/// `slow` ones libtest named, the longest running first.
fn running_tests(
    live: &[&Proc],
    uptime: u64,
    slow: &[(String, Instant)],
    now: Instant,
) -> Vec<RunningTest> {
    let mut tests: Vec<RunningTest> = live
        .iter()
        .filter_map(|p| {
            test_of(&p.args).map(|name| RunningTest {
                name,
                secs: uptime.saturating_sub(p.start_ticks) / TICKS,
            })
        })
        .collect();
    tests.extend(slow.iter().map(|(name, said)| RunningTest {
        name: name.clone(),
        secs: SLOW_AFTER + now.saturating_duration_since(*said).as_secs(),
    }));
    tests.sort_by(|a, b| b.secs.cmp(&a.secs).then_with(|| a.name.cmp(&b.name)));
    tests.truncate(RUNNING_TESTS);
    tests
}

/// The test a process with `args` runs, when it is a test binary cargo
/// built (`…/deps/<crate>-<16 hex digits>`): `<crate> <test>` for one run
/// with `--exact` and one test (as nextest runs each test), else
/// `<crate>` (libtest running its tests). A binary listing its tests runs
/// none.
pub(super) fn test_of(args: &[String]) -> Option<String> {
    let (program, rest) = args.split_first()?;
    let path = Path::new(program);
    if path.parent()?.file_name()? != "deps" || rest.iter().any(|arg| arg == "--list") {
        return None;
    }
    let (binary, hash) = path.file_name()?.to_str()?.rsplit_once('-')?;
    if hash.len() != 16 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let exact = rest.iter().any(|arg| arg == "--exact");
    let names: Vec<&String> = rest.iter().filter(|arg| !arg.starts_with('-')).collect();
    match (exact, names.as_slice()) {
        (true, [name]) => Some(format!("{binary} {name}")),
        _ => Some(binary.to_string()),
    }
}
