//! The hub's cleanup of a machine whose disk is full, as a shell script
//! run over boxd's exec API: it needs nothing of the node, whose store
//! can't write then.

use super::{DiskSpace, Freed, LowDisk};

/// The POSIX `sh` script that deletes the workspace's
/// `target/*/incremental` and, when free space is still low by `low`,
/// `target/debug/deps`. The workspace is `workspace`, or with `None` the
/// machine's `$AURA_WORKSPACE` (nothing is cleaned while that is unset).
/// It prints the free KiB before, after, and the disk's size in KiB. A
/// `target`, `target/debug` or `target/debug/deps` that is a symlink is
/// left alone, and `find` doesn't follow symlinks. `None` for a
/// workspace path the script couldn't quote.
#[must_use]
pub fn cleanup_script(workspace: Option<&str>, low: LowDisk) -> Option<String> {
    let workspace = match workspace {
        Some(path) if path.contains(['\'', '\n', '\\']) || !path.starts_with('/') => return None,
        Some(path) => format!("'{path}'"),
        None => "\"$AURA_WORKSPACE\"".to_string(),
    };
    let min_kib = low.min_free_bytes / 1024;
    let percent = low.min_free_percent;
    Some(format!(
        "w={workspace}; [ -n \"$w\" ] || {{ echo '0 0 0'; exit 0; }}; t=\"$w/target\"; \
         kib() {{ df -Pk \"$w\" | awk -v c=\"$1\" 'NR==2 {{print $c}}'; }}; \
         b=$(kib 4); s=$(kib 2); \
         if [ -d \"$t\" ] && [ ! -L \"$t\" ]; then \
         find \"$t\" -mindepth 2 -maxdepth 2 -type d -name incremental -prune -exec rm -rf {{}} +; \
         a=$(kib 4); \
         if [ \"${{a:-0}}\" -lt {min_kib} ] || [ $(( ${{a:-0}} * 100 )) -lt $(( ${{s:-0}} * {percent} )) ]; then \
         if [ ! -L \"$t/debug\" ] && [ ! -L \"$t/debug/deps\" ] && [ -d \"$t/debug/deps\" ]; then \
         rm -rf \"$t/debug/deps\"; fi; fi; fi; \
         echo \"${{b:-0}} $(kib 4) ${{s:-0}}\""
    ))
}

/// What [`cleanup_script`] printed: what it freed. `None` when its last
/// line isn't three numbers.
#[must_use]
pub fn parse_cleanup(stdout: &str) -> Option<Freed> {
    let line = stdout.lines().rev().find(|line| !line.trim().is_empty())?;
    let mut numbers = line.split_whitespace().map(str::parse::<u64>);
    let mut next = || numbers.next()?.ok().map(|kib| kib.saturating_mul(1024));
    let (before, after, total) = (next()?, next()?, next()?);
    Some(Freed::between(
        DiskSpace {
            free_bytes: before,
            total_bytes: total,
        },
        DiskSpace {
            free_bytes: after,
            total_bytes: total,
        },
    ))
}
