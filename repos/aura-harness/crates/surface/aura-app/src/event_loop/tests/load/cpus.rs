//! Which CPUs the harness's threads run on: the two kinds of core a
//! hybrid laptop has, keeping the UI on one kind when asked
//! (`AURA_LOAD_UI_CPUS=0-3`), to see how much of the spread between runs
//! comes from where the UI runs, and what the scheduler says of a thread:
//! its time on a CPU and its time waiting for one.

use std::sync::OnceLock;
use std::time::Duration;

/// What the scheduler says of this thread so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct ThreadClock {
    /// Time on a CPU
    pub(super) ran: Duration,
    /// Time ready to run, waiting for a CPU
    pub(super) waited: Duration,
}

impl ThreadClock {
    /// This thread's, from `/proc/thread-self/schedstat`; `None` where
    /// the kernel keeps no scheduler statistics.
    pub(super) fn now() -> Option<Self> {
        let text = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
        let mut fields = text.split_whitespace().map(str::parse::<u64>);
        let ran = fields.next()?.ok()?;
        let waited = fields.next()?.ok()?;
        Some(Self {
            ran: Duration::from_nanos(ran),
            waited: Duration::from_nanos(waited),
        })
    }

    /// What it says from `before` until this.
    pub(super) fn since(self, before: Self) -> Self {
        Self {
            ran: self.ran.saturating_sub(before.ran),
            waited: self.waited.saturating_sub(before.waited),
        }
    }
}

/// The CPU this thread last ran on: field 39 of `/proc/thread-self/stat`,
/// counted after the command's name, which may hold spaces.
pub(super) fn this_cpu() -> Option<usize> {
    let stat = std::fs::read_to_string("/proc/thread-self/stat").ok()?;
    let after_name = &stat[stat.rfind(')')? + 1..];
    after_name.split_whitespace().nth(36)?.parse().ok()
}

/// A kind of core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CoreKind {
    Performance,
    Efficiency,
    /// A machine with one kind
    Only,
}

impl CoreKind {
    /// What `cpu` is, by the lists in `/sys/devices/cpu_core/cpus` and
    /// `/sys/devices/cpu_atom/cpus`, which hybrid Intel machines have.
    pub(super) fn of(cpu: usize) -> Self {
        static KINDS: OnceLock<(Vec<usize>, Vec<usize>)> = OnceLock::new();
        let (performance, efficiency) = KINDS.get_or_init(|| {
            let read = |kind: &str| {
                std::fs::read_to_string(format!("/sys/devices/{kind}/cpus"))
                    .map(|list| cpu_list(&list))
                    .unwrap_or_default()
            };
            (read("cpu_core"), read("cpu_atom"))
        });
        if efficiency.contains(&cpu) {
            Self::Efficiency
        } else if performance.contains(&cpu) {
            Self::Performance
        } else {
            Self::Only
        }
    }

    /// One letter for the report: P, E, or - on a machine with one kind.
    pub(super) const fn letter(self) -> char {
        match self {
            Self::Performance => 'P',
            Self::Efficiency => 'E',
            Self::Only => '-',
        }
    }
}

/// The CPUs a list like `0-3,6` names, as the kernel writes them.
pub(super) fn cpu_list(list: &str) -> Vec<usize> {
    (list.trim().split(','))
        .filter(|part| !part.trim().is_empty())
        .flat_map(|part| {
            let part = part.trim();
            let (low, high) = part.split_once('-').unwrap_or((part, part));
            match (low.parse::<usize>(), high.parse::<usize>()) {
                (Ok(low), Ok(high)) => (low..=high).collect(),
                _ => Vec::new(),
            }
        })
        .collect()
}

/// Keep this thread, and the threads it starts from now on, on the CPUs
/// `AURA_LOAD_UI_CPUS` lists, if it lists any. `taskset` does it, given
/// this thread's id, which keeps the harness off raw system calls and
/// without a dependency of its own for them.
pub(super) fn pin_from_env() {
    let Ok(list) = std::env::var("AURA_LOAD_UI_CPUS") else {
        return;
    };
    let me = std::fs::read_link("/proc/thread-self").unwrap();
    let thread = me.file_name().unwrap().to_string_lossy().into_owned();
    let pinned = std::process::Command::new("taskset")
        .args(["--pid", "--cpu-list", list.as_str(), thread.as_str()])
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(pinned.success(), "taskset kept the UI on CPUs {list}");
}

#[test]
fn a_cpu_list_reads_as_the_kernel_writes_it() {
    assert_eq!(cpu_list("0-3"), vec![0, 1, 2, 3]);
    assert_eq!(cpu_list("4-5,7\n"), vec![4, 5, 7]);
    assert_eq!(cpu_list(""), Vec::<usize>::new());
}

#[test]
fn this_thread_is_seen_on_a_cpu_and_its_clock_moves() {
    let Some(before) = ThreadClock::now() else {
        return;
    };
    let mut spin = 0u64;
    let until = std::time::Instant::now() + Duration::from_millis(5);
    while std::time::Instant::now() < until {
        spin = spin.wrapping_add(1);
    }
    let ran = ThreadClock::now().unwrap().since(before).ran;
    assert!(
        ran >= Duration::from_millis(1),
        "{ran:?} after {spin} spins"
    );
    let cpu = this_cpu().unwrap();
    assert!(cpu < 4096);
}
