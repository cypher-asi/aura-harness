//! The hub's cleanup of a machine whose disk is full, run over boxd's
//! exec API: it needs nothing of the node, whose own database can't be
//! written then, so no turn on the machine could clean up.
//!
//! It deletes what [`super::guard`] deletes, every `target/*/incremental`
//! of the workspace, and while the disk stays at or over
//! [`super::PRUNE_AT`] full, `target/debug/deps` too: those rebuild.
//! Never sources, git or the node's data. A `target`, `target/debug` or
//! `target/debug/deps` that is a symlink is left alone, and `find` doesn't
//! follow symlinks.

use super::{percent, readable, PRUNE_AT};

/// Whether `text`, a turn's failure, says its machine's disk was full:
/// the OS's `ENOSPC`, or [`super::DiskFull`]'s refusal of the turn.
#[must_use]
pub fn is_disk_full(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("no space left on device")
        || (lower.contains("disk is") && lower.contains("turns stop at"))
}

/// The POSIX `sh` script that cleans the build files of `workspace`, or
/// with `None` of the machine's `$AURA_WORKSPACE` (nothing while that is
/// unset). It prints the free KiB before, the free KiB after, and the
/// disk's size in KiB. `None` for a path it couldn't quote.
#[must_use]
pub fn cleanup_script(workspace: Option<&str>) -> Option<String> {
    let workspace = match workspace {
        Some(path) if path.contains(['\'', '\n', '\\']) || !path.starts_with('/') => return None,
        Some(path) => format!("'{path}'"),
        None => "\"$AURA_WORKSPACE\"".to_string(),
    };
    let full = percent(PRUNE_AT);
    Some(format!(
        "w={workspace}; [ -n \"$w\" ] || {{ echo '0 0 0'; exit 0; }}; t=\"$w/target\"; \
         kib() {{ df -Pk \"$w\" | awk -v c=\"$1\" 'NR==2 {{print $c}}'; }}; \
         b=$(kib 4); s=$(kib 2); \
         if [ -d \"$t\" ] && [ ! -L \"$t\" ]; then \
         find \"$t\" -mindepth 2 -maxdepth 3 -type d -name incremental -prune -exec rm -rf {{}} +; \
         a=$(kib 4); \
         if [ $(( (${{s:-0}} - ${{a:-0}}) * 100 )) -ge $(( ${{s:-0}} * {full} )) ]; then \
         if [ ! -L \"$t/debug\" ] && [ ! -L \"$t/debug/deps\" ] && [ -d \"$t/debug/deps\" ]; then \
         rm -rf \"$t/debug/deps\"; fi; fi; fi; \
         echo \"${{b:-0}} $(kib 4) ${{s:-0}}\""
    ))
}

/// The POSIX `sh` script that frees a merge queue runner's disk when it
/// is at or over [`PRUNE_AT`] full: under `root`
/// ([`crate::queue_runner::RUNNER_HOME`]), each repo's check caches
/// (`work/<queue>/cargo-target*`, the queue's work folder being named
/// after the clone) and its clone's `target/`. It deletes their
/// `incremental` folders first, then, while the disk stays that full,
/// the caches whole: the next check builds cold. The check jail's caches
/// (`/var/lib/aura-build/checks/*/work/targets/*`, the build user's) go
/// the same way, through `sudo`. The worktrees, clones,
/// queue state and a cache that is a symlink are left alone. It prints
/// what [`cleanup_script`] prints. `None` for a root it couldn't quote.
#[must_use]
pub fn runner_cleanup_script(root: &str) -> Option<String> {
    runner_cleanup_at(
        root,
        aura_exec_merge_queue::jail::JAIL_ROOT,
        percent(PRUNE_AT),
    )
}

/// [`runner_cleanup_script`] with the check jail at `jail`, acting at
/// `full` percent.
fn runner_cleanup_at(root: &str, jail: &str, full: u8) -> Option<String> {
    let unquotable = |path: &str| path.contains(['\'', '\n', '\\']) || !path.starts_with('/');
    if unquotable(root) || unquotable(jail) {
        return None;
    }
    Some(format!(
        "r='{root}'; [ -d \"$r\" ] || {{ echo '0 0 0'; exit 0; }}; \
         kib() {{ df -Pk \"$r\" | awk -v c=\"$1\" 'NR==2 {{print $c}}'; }}; \
         b=$(kib 4); s=$(kib 2); \
         full() {{ a=$(kib 4); [ \"${{s:-0}}\" -gt 0 ] && \
         [ $(( (${{s:-0}} - ${{a:-0}}) * 100 )) -ge $(( ${{s:-0}} * {full} )) ]; }}; \
         caches() {{ for t in \"$r\"/*/work/*/cargo-target* \"$r\"/*/repo/target; do \
         [ -d \"$t\" ] && [ ! -L \"$t\" ] && printf '%s\\n' \"$t\"; done; }}; \
         jailed() {{ for t in '{jail}'/checks/*/work/targets/*; do \
         [ -d \"$t\" ] && [ ! -L \"$t\" ] && printf '%s\\n' \"$t\"; done; }}; \
         if full; then \
         caches | while IFS= read -r t; do \
         find \"$t\" -mindepth 2 -maxdepth 3 -type d -name incremental -prune -exec rm -rf {{}} +; done; \
         jailed | while IFS= read -r t; do sudo -n \
         find \"$t\" -mindepth 2 -maxdepth 3 -type d -name incremental -prune -exec rm -rf {{}} + || true; done; \
         if full; then caches | while IFS= read -r t; do rm -rf \"$t\"; done; \
         jailed | while IFS= read -r t; do sudo -n rm -rf \"$t\" || true; done; fi; fi; \
         echo \"${{b:-0}} $(kib 4) ${{s:-0}}\""
    ))
}

/// What a cleanup made room for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Freed {
    /// Bytes free now that weren't before
    pub freed: u64,
    /// Bytes free now
    pub free: u64,
    /// The disk's size
    pub total: u64,
}

impl Freed {
    /// What a chat says of it: "Freed 41.2 GiB of build files (target/);
    /// 52.0 GiB free of 98.0 GiB now."
    #[must_use]
    pub fn note(&self) -> String {
        format!(
            "Freed {} of build files (target/); {} free of {} now.",
            readable(self.freed),
            readable(self.free),
            readable(self.total)
        )
    }
}

/// What [`cleanup_script`] printed. `None` when its last line isn't
/// three numbers.
#[must_use]
pub fn parse_cleanup(stdout: &str) -> Option<Freed> {
    let line = stdout.lines().rev().find(|line| !line.trim().is_empty())?;
    let mut numbers = line.split_whitespace().map(str::parse::<u64>);
    let mut next = || numbers.next()?.ok().map(|kib| kib.saturating_mul(1024));
    let (before, after, total) = (next()?, next()?, next()?);
    Some(Freed {
        freed: after.saturating_sub(before),
        free: after,
        total,
    })
}

#[cfg(test)]
mod tests;
