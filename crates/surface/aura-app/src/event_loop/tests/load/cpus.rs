//! Which CPUs the harness's threads run on: the two kinds of core a
//! hybrid laptop has, and keeping the UI on one kind when asked
//! (`AURA_LOAD_UI_CPUS=0-3`), to see how much of the spread between runs
//! comes from where the UI runs.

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
