//! Room on a merge queue runner's disk before its node starts.
//!
//! The runner's checks build all day in caches nothing else cleans
//! (`work/<queue>/cargo-target*`, and its clone's `target/` for the hub's cloud
//! builds). On 2026-12-08 they filled `aura-queue-8ca31cee`'s disk: a
//! check failed linking, and the hub's build then could not start its
//! node, leaving its log empty. A turn's disk guard ([`crate::disk`])
//! never runs there, so the hub checks the disk itself over boxd's exec
//! API, which needs nothing of the node, each time it makes or wakes the
//! runner's machine, or finds it with a node that doesn't answer, never
//! while it has been landing. A check its node started at boot on a
//! nearly full disk may lose its cache mid-build; it fails and is
//! retried, as it would have on the full disk.

use std::time::Duration;

use super::CloudHub;
use crate::disk::cleanup::{parse_cleanup, runner_cleanup_script};
use crate::queue_runner::RUNNER_HOME;

/// Longest the cleanup may take: deleting a cold cache of tens of GiB.
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(5 * 60);

impl CloudHub {
    /// Free the runner `machine`'s disk when it is nearly full
    /// ([`runner_cleanup_script`]). Best effort: a failure is logged, and
    /// the start goes on.
    pub(super) async fn free_runner_space(&self, machine: &str) {
        let Some(script) = runner_cleanup_script(RUNNER_HOME) else {
            return;
        };
        let out = self
            .fleet
            .provider()
            .exec(machine, &script, None, CLEANUP_TIMEOUT)
            .await;
        let out = match out {
            Ok(out) if out.success() => out,
            Ok(out) => {
                tracing::warn!(%machine, stderr = %out.stderr_summary(300), "Could not check the merge queue runner's disk");
                return;
            }
            Err(error) => {
                tracing::warn!(%machine, %error, "Could not check the merge queue runner's disk");
                return;
            }
        };
        match parse_cleanup(&out.stdout_text()) {
            Some(freed) if freed.freed > 0 => {
                tracing::warn!(%machine, freed = freed.freed, free = freed.free, total = freed.total, "The merge queue runner's disk was nearly full; its check caches were deleted");
            }
            Some(freed) if freed.free == 0 && freed.total > 0 => {
                tracing::warn!(%machine, total = freed.total, "The merge queue runner's disk is full and holds no check caches to delete");
            }
            Some(_) => {}
            None => {
                tracing::warn!(%machine, stdout = %out.stdout_text(), "Could not read the merge queue runner's disk");
            }
        }
    }
}
